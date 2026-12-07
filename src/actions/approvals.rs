use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::time::ToSpan;
use regents_protocol::channel::{Decision as WireDecision, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk};

use crate::actions::messages::recipient_user_ids;
use crate::events::ApprovalUpdated;
use crate::models::{
    ApprovalContext, ApprovalKind, ApprovalPayload, ApprovalRequest, ApprovalScope, ApprovalState, Member, Run,
    RunStatus,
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
            root: run.root.clone().unwrap_or_default(),
        })
        .await?;

        publish(&approval, &ApprovalContext::of_run(&run).await?).await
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

        if approval.expires_at <= laravel::now().into() {
            expire(&mut approval).await?;
            publish(&approval, &context).await?;
            let notice = reject_expired(&approval);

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
        let notice = ServerMessage::ApprovalDecided {
            run_id: approval.run_id,
            key: approval.key.clone(),
            decision: wire(&decision),
            message: reason_message(&decision, member_name),
        };

        Ok((Ok(approval), Some((device_id, notice))))
    })
    .await?;

    if let Some((device_id, notice)) = notice {
        laravel::resolve::<DeviceHub>().await?.send(device_id, notice);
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

fn reason_message(decision: &Decision, member_name: &str) -> Option<String> {
    match decision {
        Decision::Reject(Some(reason)) => Some(format!("Rejected by {member_name}: {reason}")),
        Decision::Reject(None) => Some(format!("Rejected by {member_name}")),
        Decision::ApproveOnce | Decision::ApproveRun => None,
    }
}

fn reject_expired(approval: &ApprovalRequest) -> ServerMessage {
    ServerMessage::ApprovalDecided {
        run_id: approval.run_id,
        key: approval.key.clone(),
        decision: WireDecision::Reject,
        message: Some(EXPIRED_MESSAGE.to_owned()),
    }
}

async fn expire(approval: &mut ApprovalRequest) -> laravel::Result<()> {
    update!(approval {
        state: ApprovalState::Expired,
        decided_at: laravel::now(),
    })
    .await?;

    Ok(())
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

/// Tells the `Workspace` about the request: the owner of the `Device` gets one payload and the other participants of the
/// `Channel` get another. Inside a transaction, the event waits for the commit.
async fn publish(approval: &ApprovalRequest, context: &ApprovalContext) -> laravel::Result<()> {
    let owner = context.owner_user_id;
    let recipients = recipient_user_ids(context.channel.id).await?;
    let mut groups = Vec::new();

    let owner_is_member = Member::query()
        .filter(
            Member::workspace_id.eq(context.channel.workspace_id)
                & Member::user_id.eq(owner)
                & Member::removed_at.is_null(),
        )
        .exists()
        .await?;
    if owner_is_member {
        let participates = recipients.contains(&owner);
        groups.push((
            vec![owner],
            ApprovalPayload::for_viewer(approval, context, owner, participates),
        ));
    }
    let others: Vec<i64> = recipients.into_iter().filter(|user_id| *user_id != owner).collect();
    if let Some(&first) = others.first() {
        groups.push((others, ApprovalPayload::for_viewer(approval, context, first, true)));
    }

    ApprovalUpdated {
        workspace_id: context.channel.workspace_id,
        groups,
    }
    .dispatch()
    .await
}
