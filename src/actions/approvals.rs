use std::collections::HashMap;

use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::channel::{Decision as WireDecision, PendingApproval, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk};

use crate::actions::messages::recipient_user_ids;
use crate::actions::push_notifications::remind_due;
use crate::actions::runs::{activity, publish_activity, publish_run, runs_of_device};
use crate::events::ApprovalUpdated;
use crate::jobs::PushApproval;
use crate::models::{
    Agent, AgentActivity, ApprovalContext, ApprovalKind, ApprovalPayload, ApprovalRequest, ApprovalScope,
    ApprovalState, Member, Run, RunStatus,
};
use crate::services::device_hub::DeviceHub;

const LIFETIME_MINUTES: i64 = 30;
const EXPIRED_MESSAGE: &str = "expired without an answer";

pub enum Decision {
    ApproveOnce,
    ApproveRun,
    Reject(Option<String>),
}

#[derive(Debug, thiserror::Error)]
pub enum DecideError {
    #[error("O pedido já foi resolvido.")]
    Closed(Box<ApprovalRequest>),
    #[error("Este pedido não tem alcance de sessão.")]
    NoSessionScope,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for DecideError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// The prefix of the `key` of a request the MCP gateway opens.
pub(crate) const GATEWAY_KEY: &str = "mcp:";

/// The daemon asked for a permission of the `Run`. The same `key` twice leaves one request. A `Run` that stops
/// meanwhile gets a request that is already `Cancelled`, and a `Run` that ended gets none.
pub(crate) async fn open(run_id: i64, ask: ApprovalAsk) -> laravel::Result<()> {
    db::transaction(async |_| {
        let run = Run::query()
            .filter(Run::id.eq(run_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if run.status != RunStatus::Running {
            return Ok(());
        }
        let known = ApprovalRequest::query()
            .filter(ApprovalRequest::run_id.eq(run.id) & ApprovalRequest::key.eq(ask.key.as_str()))
            .exists()
            .await?;
        if known {
            return Ok(());
        }

        let before = activity(run.agent_id).await?;
        let (kind, action) = stored(ask.action.clone());
        let state = if run.stopping {
            ApprovalState::Cancelled
        } else {
            ApprovalState::Pending
        };
        let approval = create!(ApprovalRequest {
            run_id: run.id,
            message_id: run.message_id,
            key: ask.key.as_str(),
            part_index: ask.part.and_then(|part| i32::try_from(part).ok()),
            kind: kind,
            action: Json(action),
            cli_reason: ask.reason.clone(),
            session_rules: Json(ask.session_rules.clone()),
            state: state,
            expires_at: laravel::now() + LIFETIME_MINUTES.minutes(),
            device_name: run.device_name.clone(),
            root: run.workdir.clone().or_else(|| run.root.clone()).unwrap_or_default(),
        })
        .await?;

        let context = ApprovalContext::of_run(&run).await?;
        publish(&approval, &context).await?;
        if state == ApprovalState::Pending {
            publish_attention(&run, &context.agent, before).await?;
            // The job waits for the commit, so the worker finds the request.
            PushApproval {
                approval_id: approval.id,
            }
            .dispatch()
            .await?;
        }

        Ok(())
    })
    .await
}

/// `member` decides the `Pending` request. The first decision wins; a request that is no longer `Pending`, or whose deadline
/// passed, comes back in [`DecideError::Closed`]. The caller already authorized `member`.
pub async fn decide(
    approval_id: i64,
    member: &Member,
    member_name: &str,
    decision: Decision,
) -> Result<ApprovalRequest, DecideError> {
    let (outcome, notice) = db::transaction(async |_| {
        let mut approval = ApprovalRequest::query()
            .filter(ApprovalRequest::id.eq(approval_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if approval.state.is_terminal() {
            return Ok((Err(DecideError::Closed(Box::new(approval))), None));
        }
        let run = Run::find_or_fail(approval.run_id).await?;
        let context = ApprovalContext::of_run(&run).await?;
        let device_id = context.grant.device_id;
        let before = activity(run.agent_id).await?;

        if approval.expires_at <= laravel::now().into() {
            let notice = expire(&mut approval, &run, &context, before).await?;

            return Ok((Err(DecideError::Closed(Box::new(approval))), Some((device_id, notice))));
        }
        if matches!(decision, Decision::ApproveRun) && approval.session_rules.0.is_empty() {
            return Ok((Err(DecideError::NoSessionScope), None));
        }

        let (state, scope, reason) = match &decision {
            Decision::ApproveOnce => (ApprovalState::Approved, Some(ApprovalScope::Once), None),
            Decision::ApproveRun => (ApprovalState::Approved, Some(ApprovalScope::Run), None),
            Decision::Reject(reason) => (ApprovalState::Rejected, None, reason.clone()),
        };
        update!(approval {
            state: state,
            scope: scope,
            decided_by_member_id: member.id,
            decided_by_name: member_name,
            decided_at: laravel::now(),
            rejection_reason: reason.clone(),
        })
        .await?;
        publish(&approval, &context).await?;
        publish_attention(&run, &context.agent, before).await?;
        let notice = ServerMessage::ApprovalDecided {
            run_id: approval.run_id,
            key: approval.key.clone(),
            decision: wire(&decision),
            message: match &decision {
                Decision::Reject(reason) => Some(rejection_message(member_name, reason.as_deref())),
                Decision::ApproveOnce | Decision::ApproveRun => None,
            },
        };

        Ok((Ok(approval), Some((device_id, notice))))
    })
    .await?;

    if let Some((device_id, notice)) = notice {
        deliver(device_id, notice).await?;
    }

    outcome
}

fn wire(decision: &Decision) -> WireDecision {
    match decision {
        Decision::ApproveOnce => WireDecision::ApproveOnce,
        Decision::ApproveRun => WireDecision::ApproveRun,
        Decision::Reject(_) => WireDecision::Reject,
    }
}

fn rejection_message(member_name: &str, reason: Option<&str>) -> String {
    match reason {
        Some(reason) => format!("Rejected by {member_name}: {reason}"),
        None => format!("Rejected by {member_name}"),
    }
}

/// Writes `Expired`, tells the `Workspace` and returns the refusal that the daemon must get after the commit.
async fn expire(
    approval: &mut ApprovalRequest,
    run: &Run,
    context: &ApprovalContext,
    before: AgentActivity,
) -> laravel::Result<ServerMessage> {
    update!(approval {
        state: ApprovalState::Expired,
        decided_at: laravel::now(),
    })
    .await?;
    publish(approval, context).await?;
    publish_attention(run, &context.agent, before).await?;

    Ok(ServerMessage::ApprovalDecided {
        run_id: approval.run_id,
        key: approval.key.clone(),
        decision: WireDecision::Reject,
        message: Some(EXPIRED_MESSAGE.to_owned()),
    })
}

/// Sends the decision to the daemon that asked. The gateway's own requests are not the daemon's: it answers them itself.
async fn deliver(device_id: i64, notice: ServerMessage) -> laravel::Result<()> {
    if !matches!(&notice, ServerMessage::ApprovalDecided { key, .. } if key.starts_with(GATEWAY_KEY)) {
        laravel::resolve::<DeviceHub>().await?.send(device_id, notice);
    }

    Ok(())
}

/// Expires each `Pending` request whose deadline passed and refuses it in the daemon. A request that another
/// transaction closed first stays as it is, so a second run sends nothing.
pub async fn expire_due() -> laravel::Result<()> {
    let now: Timestamp = laravel::now().into();
    let due = ApprovalRequest::query()
        .filter(ApprovalRequest::state.eq(ApprovalState::Pending) & ApprovalRequest::expires_at.le(now))
        .order_by(ApprovalRequest::id)
        .get()
        .await?;

    for due in due {
        let notice = db::transaction(async |_| {
            let mut approval = ApprovalRequest::query()
                .filter(ApprovalRequest::id.eq(due.id))
                .lock_for_update()
                .first_or_fail()
                .await?;
            if approval.state != ApprovalState::Pending || approval.expires_at > now {
                return Ok(None);
            }
            let run = Run::find_or_fail(approval.run_id).await?;
            let context = ApprovalContext::of_run(&run).await?;
            let before = activity(run.agent_id).await?;
            let notice = expire(&mut approval, &run, &context, before).await?;

            Ok(Some((context.grant.device_id, notice)))
        })
        .await?;

        if let Some((device_id, notice)) = notice {
            deliver(device_id, notice).await?;
        }
    }

    Ok(())
}

pub async fn approval_expiry() -> laravel::Result<()> {
    expire_due().await?;
    remind_due().await
}

/// The caller of one gateway request is gone: nobody waits for the answer any more.
pub(crate) async fn cancel_one(approval_id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut approval = ApprovalRequest::query()
            .filter(ApprovalRequest::id.eq(approval_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if approval.state.is_terminal() {
            return Ok(());
        }
        let run = Run::find_or_fail(approval.run_id).await?;
        let context = ApprovalContext::of_run(&run).await?;
        let before = activity(run.agent_id).await?;
        update!(approval {
            state: ApprovalState::Cancelled,
            decided_at: laravel::now(),
        })
        .await?;
        publish(&approval, &context).await?;
        publish_attention(&run, &context.agent, before).await
    })
    .await
}

/// The `Run` ended or is ending: its `Pending` requests become `Cancelled`. The caller holds the lock of the `Run` and
/// publishes the `Run`; the daemon hears nothing, because its `Run` is gone or stops on its own.
pub(crate) async fn cancel(run_id: i64) -> laravel::Result<()> {
    let pending = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.eq(run_id) & ApprovalRequest::state.eq(ApprovalState::Pending))
        .order_by(ApprovalRequest::id)
        .lock_for_update()
        .get()
        .await?;
    if pending.is_empty() {
        return Ok(());
    }

    let run = Run::find_or_fail(run_id).await?;
    let context = ApprovalContext::of_run(&run).await?;
    for mut approval in pending {
        update!(approval {
            state: ApprovalState::Cancelled,
            decided_at: laravel::now(),
        })
        .await?;
        publish(&approval, &context).await?;
    }

    Ok(())
}

/// The decisions that the daemon of `device_id` missed: for each claimed request of its own, the `approval.decided`
/// that `decide` or `expire_due` sent. `Cancelled`, unknown and foreign requests give nothing.
pub async fn decided_for(device_id: i64, pending: &[PendingApproval]) -> laravel::Result<Vec<ServerMessage>> {
    let claimed: Vec<i64> = pending.iter().map(|claim| claim.run_id).collect();
    let own: Vec<i64> = runs_of_device(device_id, &claimed)
        .await?
        .into_iter()
        .map(|run| run.id)
        .collect();
    let known = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.is_in(&own))
        .order_by(ApprovalRequest::id)
        .get()
        .await?;

    Ok(pending
        .iter()
        .filter_map(|claim| {
            known
                .iter()
                .find(|approval| approval.run_id == claim.run_id && approval.key == claim.key)
                .and_then(recorded)
        })
        .collect())
}

fn recorded(approval: &ApprovalRequest) -> Option<ServerMessage> {
    let (decision, message) = match (approval.state, approval.scope) {
        (ApprovalState::Approved, Some(ApprovalScope::Run)) => (WireDecision::ApproveRun, None),
        (ApprovalState::Approved, _) => (WireDecision::ApproveOnce, None),
        (ApprovalState::Rejected, _) => {
            let name = approval.decided_by_name.as_deref().unwrap_or_default();
            (
                WireDecision::Reject,
                Some(rejection_message(name, approval.rejection_reason.as_deref())),
            )
        }
        (ApprovalState::Expired, _) => (WireDecision::Reject, Some(EXPIRED_MESSAGE.to_owned())),
        (ApprovalState::Pending | ApprovalState::Cancelled, _) => return None,
    };

    Some(ServerMessage::ApprovalDecided {
        run_id: approval.run_id,
        key: approval.key.clone(),
        decision,
        message,
    })
}

/// The kind and the action as the table keeps them: an action this server does not know becomes a `tool` named `unknown`.
fn stored(action: ApprovalAction) -> (ApprovalKind, ApprovalAction) {
    match action {
        ApprovalAction::Command { .. } => (ApprovalKind::Command, action),
        ApprovalAction::Edit { .. } => (ApprovalKind::Edit, action),
        ApprovalAction::Tool { .. } => (ApprovalKind::Tool, action),
        ApprovalAction::Unknown => (
            ApprovalKind::Tool,
            ApprovalAction::Tool {
                name: "unknown".to_owned(),
                input: serde_json::Value::Null,
            },
        ),
    }
}

/// A request opened or closed: the `Run` has a new count of `Pending` requests and its `Agent` may have a new activity.
async fn publish_attention(run: &Run, agent: &Agent, before: AgentActivity) -> laravel::Result<()> {
    publish_run(agent, run).await?;
    publish_activity(agent, before).await
}

/// How many `Pending` requests the `Run` has.
pub async fn pending_count(run_id: i64) -> laravel::Result<i64> {
    Ok(pending_counts(&[run_id]).await?.get(&run_id).copied().unwrap_or(0))
}

/// The `Pending` requests of each `Run` in `run_ids` that has any, in one query.
pub async fn pending_counts(run_ids: &[i64]) -> laravel::Result<HashMap<i64, i64>> {
    if run_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let pending = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.is_in(run_ids) & ApprovalRequest::state.eq(ApprovalState::Pending))
        .get()
        .await?;
    let mut counts = HashMap::new();
    for approval in pending {
        *counts.entry(approval.run_id).or_insert(0) += 1;
    }

    Ok(counts)
}

/// The `Pending` requests of the `Workspace` that `viewer` can decide, soonest deadline first. `channel_ids` are the
/// `Channel`s where the `Member` participates.
pub async fn attention(
    agent_ids: &[i64],
    viewer: &Member,
    channel_ids: &[i64],
) -> laravel::Result<Vec<ApprovalPayload>> {
    let pending = pending_of(agent_ids).await?;
    let runs: Vec<&Run> = pending.iter().map(|approval| &*approval.run).collect();
    let contexts = ApprovalContext::of_runs(&runs).await?;
    let mut payloads = Vec::new();
    for approval in &pending {
        let context = &contexts[&approval.run_id];
        let participates = channel_ids.contains(&context.channel.id);
        let payload = ApprovalPayload::for_viewer(approval, context, viewer.user_id, viewer.id, participates);
        if payload.can_decide {
            payloads.push(payload);
        }
    }

    Ok(payloads)
}

/// The `DeviceGrant` changed its lock: each `Pending` request of its `Agent`s goes again to the `Workspace`, with the new
/// `can_decide` of each viewer.
pub(crate) async fn republish(grant_id: i64) -> laravel::Result<()> {
    let mut agent_ids: Vec<i64> = Run::query()
        .filter(Run::device_grant_id.eq(grant_id) & Run::status.eq(RunStatus::Running))
        .get()
        .await?
        .into_iter()
        .map(|run| run.agent_id)
        .collect();
    agent_ids.sort_unstable();
    agent_ids.dedup();
    let pending = pending_of(&agent_ids).await?;
    let runs: Vec<&Run> = pending.iter().map(|approval| &*approval.run).collect();
    let contexts = ApprovalContext::of_runs(&runs).await?;
    for approval in &pending {
        publish(approval, &contexts[&approval.run_id]).await?;
    }

    Ok(())
}

async fn pending_of(agent_ids: &[i64]) -> laravel::Result<Vec<ApprovalRequest>> {
    if agent_ids.is_empty() {
        return Ok(Vec::new());
    }
    ApprovalRequest::query()
        .with(ApprovalRequest::run)
        .has_where(ApprovalRequest::run, Run::agent_id.is_in(agent_ids))
        .filter(ApprovalRequest::state.eq(ApprovalState::Pending))
        .order_by(ApprovalRequest::expires_at)
        .order_by(ApprovalRequest::id)
        .get()
        .await
}

/// Tells the `Workspace` about the request: the owner of the `Device` gets one payload and the other participants of the
/// `Channel` get another. Inside a transaction, the event waits for the commit.
async fn publish(approval: &ApprovalRequest, context: &ApprovalContext) -> laravel::Result<()> {
    let owner = context.owner_user_id;
    let recipients = recipient_user_ids(context.channel.id).await?;
    let user_ids: Vec<i64> = recipients.iter().copied().chain([owner]).collect();
    let member_ids: HashMap<i64, i64> = Member::query()
        .filter(
            Member::workspace_id.eq(context.channel.workspace_id)
                & Member::user_id.is_in(&user_ids)
                & Member::removed_at.is_null(),
        )
        .get()
        .await?
        .into_iter()
        .map(|member| (member.user_id, member.id))
        .collect();
    let mut groups = Vec::new();

    if let Some(&member_id) = member_ids.get(&owner) {
        let participates = recipients.contains(&owner);
        groups.push((
            vec![owner],
            ApprovalPayload::for_viewer(approval, context, owner, member_id, participates),
        ));
    }
    let others: Vec<i64> = recipients.into_iter().filter(|user_id| *user_id != owner).collect();
    // The label of a `DirectMessage` names the other person, so each viewer there gets a payload of their own.
    let viewers = match context.direct {
        Some(_) => others.iter().map(|user_id| vec![*user_id]).collect(),
        None if others.is_empty() => Vec::new(),
        None => vec![others],
    };
    for users in viewers {
        let first = users[0];
        let Some(&member_id) = member_ids.get(&first) else {
            continue;
        };
        groups.push((
            users,
            ApprovalPayload::for_viewer(approval, context, first, member_id, true),
        ));
    }

    ApprovalUpdated {
        workspace_id: context.channel.workspace_id,
        groups,
    }
    .dispatch()
    .await
}
