use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};

use laravel::db::{self, AnyTransaction};
use laravel::model::{create, update};
use regents_protocol::channel::ServerMessage;

use crate::actions::agents::active_user_ids;
use crate::actions::messages::recipient_user_ids;
use crate::actions::run_input;
use crate::events::{AgentUpdated, MessageCreated, RunUpdated};
use crate::models::{
    Agent, AgentActivity, Author, Channel, Device, DeviceGrant, DeviceState, Message, MessagePayload, Run, RunCause,
    RunPayload, RunStatus, WaitReason,
};
use crate::services::device_hub::DeviceHub;

/// Queues the `Run` that `trigger` asks of `agent`, or adds `trigger` to the `Run` that still waits. The caller holds
/// the lock of `channel`. Returns the `Device` to dispatch when this call created a `Run`.
pub async fn enqueue(
    tx: &mut AnyTransaction<'_>,
    trigger: &Message,
    agent: &Agent,
    channel: &mut Channel,
) -> laravel::Result<Option<i64>> {
    let agent = Agent::query()
        .filter(Agent::id.eq(agent.id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    if agent.is_paused() {
        return Ok(None);
    }

    let waiting = Run::query()
        .filter(Run::agent_id.eq(agent.id) & Run::channel_id.eq(channel.id) & Run::status.eq(RunStatus::Queued))
        .lock_for_update()
        .first()
        .await?;
    if let Some(run) = waiting {
        add_trigger(tx, &run, trigger).await?;

        return Ok(None);
    }

    let before = activity(agent.id).await?;
    let sequence = channel.last_sequence + 1;
    update!(channel {
        last_sequence: sequence
    })
    .await?;
    let reply = create!(Message {
        channel_id: channel.id,
        agent_id: agent.id,
        sequence,
        body: "",
    })
    .await?;
    let grant = DeviceGrant::find_or_fail(agent.device_grant_id).await?;
    let device = Device::find_or_fail(grant.device_id).await?;
    let run = create!(Run {
        agent_id: agent.id,
        channel_id: channel.id,
        message_id: reply.id,
        status: RunStatus::Queued,
        agent_name: agent.name.clone(),
        device_name: device.name.clone(),
        cli: agent.cli,
        triggered_at: trigger.created_at,
    })
    .await?;
    add_trigger(tx, &run, trigger).await?;

    MessageCreated {
        workspace_id: channel.workspace_id,
        payload: MessagePayload::new(&reply, Author::agent(&agent), Some(&run)),
        recipient_user_ids: recipient_user_ids(channel.id).await?,
    }
    .dispatch()
    .await?;
    publish_activity(&agent, before).await?;

    Ok(Some(device.id))
}

/// Starts every `Run` of the `Device` that may start and tells the daemon, after the commit.
pub async fn dispatch(device_id: i64) -> laravel::Result<()> {
    let starts = db::transaction(async |_| start_runs(device_id).await).await?;
    if starts.is_empty() {
        return Ok(());
    }

    let hub = laravel::resolve::<DeviceHub>().await?;
    for start in starts {
        if !hub.send(device_id, start) {
            tracing::warn!(device_id, "the daemon is not connected to receive run.start");
        }
    }

    Ok(())
}

/// A `Run` that is `Queued` stops now, caused by a `Member`. Any other `Run` stays as it is.
pub async fn stop(run: &Run) -> laravel::Result<Run> {
    let (run, device_id) = db::transaction(async |_| {
        let mut run = Run::query()
            .filter(Run::id.eq(run.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if run.status != RunStatus::Queued {
            return Ok((run, None));
        }

        let agent = Agent::query()
            .with(Agent::device_grant)
            .filter(Agent::id.eq(run.agent_id))
            .first_or_fail()
            .await?;
        let before = activity(agent.id).await?;
        update!(run {
            status: RunStatus::Stopped,
            cause: RunCause::Member,
            finished_at: laravel::now(),
            wait_reason: None::<WaitReason>,
        })
        .await?;
        publish_run(&agent, &run).await?;
        publish_activity(&agent, before).await?;

        Ok((run, Some(agent.device_grant.device_id)))
    })
    .await?;

    if let Some(device_id) = device_id {
        dispatch(device_id).await?;
    }

    Ok(run)
}

/// The activity of each `Agent` of the `Workspace` that has an active `Run`. Missing `Agent`s are idle.
pub async fn activities(workspace_id: i64) -> laravel::Result<HashMap<i64, AgentActivity>> {
    let runs = Run::query()
        .has_where(Run::agent, Agent::workspace_id.eq(workspace_id))
        .filter(Run::status.is_in(ACTIVE))
        .get()
        .await?;

    Ok(fold_activity(&runs))
}

/// The ids of the `Agent`s with a `Queued` or `Running` `Run` in the `Channel`.
pub async fn active_agent_ids(channel_id: i64) -> laravel::Result<HashSet<i64>> {
    Ok(Run::query()
        .filter(Run::channel_id.eq(channel_id) & Run::status.is_in(ACTIVE))
        .get()
        .await?
        .into_iter()
        .map(|run| run.agent_id)
        .collect())
}

const ACTIVE: [RunStatus; 2] = [RunStatus::Queued, RunStatus::Running];

fn fold_activity(runs: &[Run]) -> HashMap<i64, AgentActivity> {
    let mut activities = HashMap::new();
    for run in runs {
        let seen = activities.entry(run.agent_id).or_insert(AgentActivity::Idle);
        *seen = match (run.status, *seen) {
            (RunStatus::Running, _) | (_, AgentActivity::Running) => AgentActivity::Running,
            _ => AgentActivity::Queued,
        };
    }

    activities
}

async fn activity(agent_id: i64) -> laravel::Result<AgentActivity> {
    let runs = Run::query()
        .filter(Run::agent_id.eq(agent_id) & Run::status.is_in(ACTIVE))
        .get()
        .await?;

    Ok(fold_activity(&runs)
        .get(&agent_id)
        .copied()
        .unwrap_or(AgentActivity::Idle))
}

async fn add_trigger(tx: &mut AnyTransaction<'_>, run: &Run, trigger: &Message) -> laravel::Result<()> {
    let (run_id, message_id, now) = (run.id, trigger.id, laravel::now());
    db::query!(
        tx,
        "INSERT INTO run_triggers (run_id, message_id, created_at)
         VALUES ({run_id}, {message_id}, {now})
         ON CONFLICT (run_id, message_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}

async fn start_runs(device_id: i64) -> laravel::Result<Vec<ServerMessage>> {
    let device = Device::query()
        .filter(Device::id.eq(device_id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    let owned = Agent::query()
        .with(Agent::device_grant)
        .has_where(Agent::device_grant, DeviceGrant::device_id.eq(device_id))
        .get()
        .await?;
    let owned_ids: Vec<i64> = owned.iter().map(|agent| agent.id).collect();
    let active: HashMap<i64, &Agent> = owned
        .iter()
        .filter(|agent| !agent.is_paused() && agent.device_grant.revoked_at.is_none())
        .map(|agent| (agent.id, agent))
        .collect();
    let active_ids: Vec<i64> = active.keys().copied().collect();

    let running = Run::query()
        .filter(Run::status.eq(RunStatus::Running) & Run::agent_id.is_in(&owned_ids))
        .get()
        .await?;
    let mut agents_blocked: HashSet<i64> = running.iter().map(|run| run.agent_id).collect();
    let mut roots_blocked: Vec<String> = running.into_iter().filter_map(|run| run.root).collect();

    let queued = Run::query()
        .filter(Run::status.eq(RunStatus::Queued) & Run::agent_id.is_in(&active_ids))
        .order_by(Run::triggered_at)
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await?;
    let mut before = HashMap::new();
    for run in &queued {
        if let Entry::Vacant(slot) = before.entry(run.agent_id) {
            slot.insert(activity(run.agent_id).await?);
        }
    }

    let mut starts = Vec::new();
    for mut run in queued {
        let agent = active[&run.agent_id];
        let reason = if device.state != DeviceState::Online {
            Some(WaitReason::DeviceOffline)
        } else if agents_blocked.contains(&agent.id) {
            Some(WaitReason::AgentBusy)
        } else if run.held || roots_blocked.iter().any(|root| overlaps(&agent.root, root)) {
            Some(WaitReason::RootBusy)
        } else {
            None
        };
        agents_blocked.insert(agent.id);
        roots_blocked.push(agent.root.clone());

        match reason {
            Some(reason) if run.wait_reason != Some(reason) => {
                update!(run { wait_reason: reason }).await?;
                publish_run(agent, &run).await?;
            }
            Some(_) => {}
            None => {
                update!(run {
                    status: RunStatus::Running,
                    started_at: laravel::now(),
                    root: agent.root.clone(),
                    wait_reason: None::<WaitReason>,
                })
                .await?;
                let (input, input_sequence) = run_input::build(&run).await?;
                update!(run {
                    input_sequence: input_sequence
                })
                .await?;
                publish_run(agent, &run).await?;
                starts.push(ServerMessage::RunStart {
                    run_id: run.id,
                    cli: agent.cli.as_str().to_owned(),
                    model: agent.model.clone(),
                    root: agent.root.clone(),
                    native_session_id: None,
                    input,
                });
            }
        }
    }

    for (agent_id, before) in before {
        publish_activity(active[&agent_id], before).await?;
    }

    Ok(starts)
}

/// `true` when the two folders are the same or one holds the other.
fn overlaps(first: &str, second: &str) -> bool {
    inside(first, second) || inside(second, first)
}

fn inside(path: &str, folder: &str) -> bool {
    path.strip_prefix(folder.trim_end_matches('/'))
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

/// Inside a transaction, the event waits for the commit.
async fn publish_run(agent: &Agent, run: &Run) -> laravel::Result<()> {
    RunUpdated {
        workspace_id: agent.workspace_id,
        payload: RunPayload::new(run),
        recipient_user_ids: recipient_user_ids(run.channel_id).await?,
    }
    .dispatch()
    .await
}

/// Tells the `Workspace` when the activity of the `Agent` is not what it was in `before`.
async fn publish_activity(agent: &Agent, before: AgentActivity) -> laravel::Result<()> {
    let activity = activity(agent.id).await?;
    if activity == before {
        return Ok(());
    }

    AgentUpdated {
        workspace_id: agent.workspace_id,
        agent_id: agent.id,
        paused: agent.is_paused(),
        activity,
        recipient_user_ids: active_user_ids(agent.workspace_id).await?,
    }
    .dispatch()
    .await
}
