use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

use laravel::db::{self, AnyTransaction, Json};
use laravel::model::{create, update};
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::channel::{LiveRun, RejectReason, Secrets, ServerMessage};
use regents_protocol::run::{FinishResult, Part, PlanState, RunEvent, ToolState};
use serde_json::json;

use crate::actions::agents::active_user_ids;
use crate::actions::approvals::{self, pending_count, pending_counts};
use crate::actions::budgets;
use crate::actions::mentions;
use crate::actions::message_changes;
use crate::actions::message_pushes::schedule_pushes;
use crate::actions::messages::{lock, lock_chain, notice, recipient_user_ids, trigger_from_agent};
use crate::actions::run_alerts;
use crate::actions::run_input;
use crate::actions::run_origin;
use crate::actions::run_retries::{last_retries, payload_of, retry_outlooks};
use crate::actions::task_worktrees;
use crate::actions::tasks;
use crate::actions::threads::summary;
use crate::events::{AgentUpdated, MessageCreated, RunUpdated, ThreadUpdated};
use crate::models::{
    Agent, AgentActivity, AgentCli, AgentSecret, AgentSession, Author, Channel, ChannelRoot, ConversationRef, Device,
    DeviceGrant, DeviceState, Exhaustion, Message, MessagePayload, Notice, ProjectedPart, Run, RunCause, RunDetails,
    RunStatus, RunTrigger, RunTriggerKind, SessionStart, Task, WaitReason,
};
use crate::services::device_hub::DeviceHub;
use crate::support::paths::contains;

/// Queues the `Run` that `trigger` asks of `agent`, or adds `trigger` to the `Run` that still waits. The caller holds
/// the lock of `channel`. Returns the `Device` to dispatch when this call created a `Run`.
pub async fn enqueue(
    tx: &mut AnyTransaction<'_>,
    trigger: &Message,
    agent: &Agent,
    channel: &mut Channel,
    triggered_by: Option<&Run>,
) -> laravel::Result<Option<i64>> {
    let agent = Agent::query()
        .filter(Agent::id.eq(agent.id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    if agent.is_archived() {
        return Ok(None);
    }
    let task = tasks::of_thread(channel).await?;
    if task.as_ref().is_some_and(|(task, _)| task.paused_at.is_some()) {
        return Ok(None);
    }
    // A paused `Agent` still takes the `Task` of its own `Column`: the `Run` waits in the queue, blocked.
    if agent.is_paused()
        && !task
            .as_ref()
            .is_some_and(|(_, column)| column.agent_id == Some(agent.id))
    {
        return Ok(None);
    }
    if agent.is_maestro && !agent.is_bound() {
        notice(channel, &Notice::MaestroUnbound).await?;
        return Ok(None);
    }
    if budgets::blocks(tx, &agent, channel).await?.is_some() {
        return Ok(None);
    }

    let task_row = task.as_ref().map(|(task, _)| task);
    let origin_member_id = run_origin::origin_at_queue(trigger, triggered_by, task_row, None, None).await?;
    // The `Maestro` merges a Mention only into the queued `Run` of the same origin: each `Member` has its own `Session`.
    let mut waiting = Run::query()
        .filter(Run::agent_id.eq(agent.id) & Run::channel_id.eq(channel.id) & Run::status.eq(RunStatus::Queued));
    if agent.is_maestro {
        waiting = match origin_member_id {
            Some(id) => waiting.filter(Run::origin_member_id.eq(id)),
            None => waiting.filter(Run::origin_member_id.is_null()),
        };
    }
    let waiting = waiting.lock_for_update().first().await?;
    if let Some(mut run) = waiting {
        // Two `Member`s in one `Run`: a chain from it reaches the `Maestro` with no origin, so neither borrows the other's
        // reach (Spec 4.3).
        if run.origin_member_id.is_some() && run.origin_member_id != origin_member_id {
            update!(run {
                origin_member_id: None::<i64>,
            })
            .await?;
        }
        add_trigger(tx, &run, trigger).await?;

        return Ok(None);
    }

    let entry = task.as_ref().map(|(task, _)| task.entry);
    // Boxed: the future of `create_run` would grow every trigger until a debug build overflows the stack of a test thread.
    let origin = Origin {
        cascade_id: triggered_by.map(|run| run.cascade_id.unwrap_or(run.id)),
        task_entry: entry,
        origin_member_id,
        ..Origin::default()
    };
    let (_, device_id) = Box::pin(create_run(tx, trigger, &agent, channel, origin)).await?;

    Ok(Some(device_id))
}

/// What a `Run` comes from, besides its trigger.
#[derive(Default)]
pub(crate) struct Origin<'a> {
    pub(crate) cascade_id: Option<i64>,
    pub(crate) task_entry: Option<i32>,
    pub(crate) routine_id: Option<i64>,
    pub(crate) retry_of: Option<&'a Run>,
    /// The origin `Member` (Spec 4.2), from `run_origin::origin_at_queue`.
    pub(crate) origin_member_id: Option<i64>,
}

/// Queues a new `Run` of `agent` in `channel`, with its reply `Message` and `trigger`. It checks nothing: the caller decides
/// that `agent` may take the trigger, holds the lock of `channel` and of `agent`, and dispatches the returned `Device`.
pub(crate) async fn create_run(
    tx: &mut AnyTransaction<'_>,
    trigger: &Message,
    agent: &Agent,
    channel: &mut Channel,
    origin: Origin<'_>,
) -> laravel::Result<(Run, i64)> {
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
    let Some(grant_id) = agent.device_grant_id else {
        return Err(laravel::Error::msg(format!(
            "the Agent {} has no DeviceGrant to take a Run",
            agent.id
        )));
    };
    let grant = DeviceGrant::find_or_fail(grant_id).await?;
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
        cascade_id: origin.cascade_id,
        task_entry: origin.task_entry,
        routine_id: origin.routine_id,
        retry_of_id: origin.retry_of.map(|run| run.id),
        origin_member_id: origin.origin_member_id,
    })
    .await?;
    add_trigger(tx, &run, trigger).await?;
    ensure_session(agent, channel.id, run_origin::session_key(&run, agent).await?).await?;

    let recipient_user_ids = recipient_user_ids(channel.id).await?;
    let mut payload = MessagePayload::new(
        &reply,
        Author::agent(agent),
        Some(&run),
        Some(Vec::new()),
        0,
        ConversationRef::of(channel).await?,
    );
    if let Some(shown) = &mut payload.run {
        shown.retry_of_message_id = origin.retry_of.map(|run| run.message_id);
    }
    MessageCreated {
        workspace_id: channel.workspace_id,
        payload,
        recipient_user_ids: recipient_user_ids.clone(),
    }
    .dispatch()
    .await?;
    if channel.parent_message_id.is_some() {
        ThreadUpdated {
            workspace_id: channel.workspace_id,
            payload: summary(channel).await?,
            recipient_user_ids,
        }
        .dispatch()
        .await?;
    }
    publish_activity(agent, before).await?;

    Ok((run, device.id))
}

/// Starts every `Run` of the `Device` that may start and tells the daemon, after the commit.
pub async fn dispatch(device_id: i64) -> laravel::Result<()> {
    start(device_id, false).await
}

/// Like [`dispatch`], after the `Run`s of the `Device` that the daemon refused with `root_busy` stop being held. Call it
/// when a `Run` of the `Device` ends, and when the daemon connects.
pub async fn release_held_and_dispatch(device_id: i64) -> laravel::Result<()> {
    start(device_id, true).await
}

async fn start(device_id: i64, release: bool) -> laravel::Result<()> {
    // Boxed: stopping a `Queued` `Run` dispatches the `Device` again.
    Box::pin(budgets::stop_queued_of_exhausted(device_id)).await?;
    let starts = db::transaction(async |_| start_runs(device_id, release).await).await?;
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

/// A `Queued` `Run` stops now, caused by a `Member`. A `Running` one stops now when the daemon is gone, and otherwise
/// asks the daemon to stop it. Any other `Run` stays as it is.
pub async fn stop(run: &Run) -> laravel::Result<Run> {
    stop_because(run, RunCause::Member).await
}

/// `stop_because` with the cause `budget`, which keeps the numbers of the `Budget` that cut the `Run` for its footer.
pub(crate) async fn stop_for_budget(run: &Run, exhaustion: &Exhaustion) -> laravel::Result<Run> {
    let mut current = Run::find_or_fail(run.id).await?;
    if matches!(current.status, RunStatus::Queued | RunStatus::Running) && !current.stopping {
        update!(current {
            budget_cut: Some(Json(Box::new(exhaustion.clone()))),
        })
        .await?;
    }

    stop_because(&current, RunCause::Budget).await
}

/// `stop` with the cause the `Run` ends with. It is set when the stop is asked and stays until the daemon says `finished`.
pub(crate) async fn stop_because(run: &Run, cause: RunCause) -> laravel::Result<Run> {
    let hub = laravel::resolve::<DeviceHub>().await?;
    let (run, device_id) = db::transaction(async |_| {
        let mut run = Run::query()
            .filter(Run::id.eq(run.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if !matches!(run.status, RunStatus::Queued | RunStatus::Running) || run.stopping {
            return Ok((run, None));
        }

        let agent = Agent::find_or_fail(run.agent_id).await?;
        let device_id = device_of(&run, &agent).await?;
        let before = activity(agent.id).await?;
        if run.status == RunStatus::Running
            && device_id.is_some_and(|device_id| hub.send(device_id, ServerMessage::RunStop { run_id: run.id }))
        {
            update!(run {
                stopping: true,
                cause: cause,
            })
            .await?;
            approvals::cancel(run.id).await?;
            publish_run(&agent, &run).await?;
            publish_activity(&agent, before).await?;

            return Ok((run, None));
        }

        stop_now(&mut run, cause).await?;
        approvals::cancel(run.id).await?;
        publish_run(&agent, &run).await?;
        publish_activity(&agent, before).await?;

        Ok((run, device_id))
    })
    .await?;

    if let Some(device_id) = device_id {
        dispatch(device_id).await?;
    }

    Ok(run)
}

/// The `Device` of the `DeviceGrant` of `run` ([`Run::grant_id`]).
pub(crate) async fn device_of(run: &Run, agent: &Agent) -> laravel::Result<Option<i64>> {
    Ok(match run.grant_id(agent) {
        Some(grant_id) => DeviceGrant::find(grant_id).await?.map(|grant| grant.device_id),
        None => None,
    })
}

/// The ids of the `DeviceGrant`s of the `Device`, revoked ones included.
async fn grant_ids_of(device_id: i64) -> laravel::Result<Vec<i64>> {
    Ok(DeviceGrant::query()
        .filter(DeviceGrant::device_id.eq(device_id))
        .get()
        .await?
        .into_iter()
        .map(|grant| grant.id)
        .collect())
}

/// The `Running` `Run`s that started on a `DeviceGrant` of the `Device`, locked.
async fn running_on(device_id: i64) -> laravel::Result<Vec<Run>> {
    let grant_ids = grant_ids_of(device_id).await?;
    Run::query()
        .filter(Run::status.eq(RunStatus::Running) & Run::device_grant_id.is_in(&grant_ids))
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await
}

async fn stop_now(run: &mut Run, cause: RunCause) -> laravel::Result<()> {
    update!(run {
        status: RunStatus::Stopped,
        cause: cause,
        finished_at: laravel::now(),
        wait_reason: None::<WaitReason>,
        stopping: false,
    })
    .await?;

    run_alerts::announce_end(run).await?;
    task_worktrees::after_run(run).await
}

const SAVE_EVERY: Duration = Duration::from_secs(1);

/// What one daemon connection holds in memory about the `Run`s that sent events: the projection and how far it is saved.
/// The connection drops it when it ends, and the daemon resends what the database does not have.
#[derive(Default)]
pub struct LiveRuns(HashMap<i64, Live>);

struct Live {
    run: Run,
    parts: Vec<ProjectedPart>,
    applied: i64,
    saved: i64,
    saved_at: Instant,
    dirty: bool,
}

impl LiveRuns {
    /// The last open `tool` part with this name: where the card of a gateway approval belongs.
    pub fn open_tool(&self, run_id: i64, name: &str) -> Option<u32> {
        let index = self.0.get(&run_id)?.parts.iter().rposition(|projected| {
            projected.open && matches!(&projected.part, Part::Tool { name: own, .. } if own == name)
        })?;

        u32::try_from(index).ok()
    }

    /// Forgets a `Run` whose projection restarts, so the next event loads it again.
    pub fn forget(&mut self, run_id: i64) {
        self.0.remove(&run_id);
    }
}

#[derive(Default)]
pub struct Applied {
    /// The `Run` and the `run.delta` data to publish.
    pub delta: Option<(Run, serde_json::Value)>,
    /// The sequence the daemon may drop.
    pub ack: Option<i64>,
}

/// Applies one event of the daemon to the `Run`, and saves the projection when a part closes, when the `Run` finishes and
/// once per second.
pub async fn apply(
    device: &Device,
    live: &mut LiveRuns,
    run_id: i64,
    sequence: i64,
    event: RunEvent,
) -> laravel::Result<Applied> {
    let finished = matches!(event, RunEvent::Finished { .. });
    let Some(entry) = load(device, live, run_id).await? else {
        return Ok(Applied::default());
    };

    if entry.run.status.is_terminal() {
        return gone(device, sequence, finished).await;
    }
    if entry.run.status != RunStatus::Running {
        tracing::warn!(run_id, "the daemon sent an event of a Run that is not running");

        return Ok(Applied::default());
    }
    if sequence != entry.applied + 1 {
        return Ok(Applied {
            delta: None,
            ack: Some(entry.saved),
        });
    }

    entry.applied = sequence;
    entry.dirty = true;
    project(&mut entry.parts, &event);
    if let RunEvent::Started { native_session_id } = &event {
        record_session(entry.run.id, native_session_id).await?;
    }
    if let RunEvent::Workdir { root, stale_base } = &event {
        record_workdir(&mut entry.run, &device.name, root, *stale_base).await?;
    }
    if let RunEvent::UsageUpdated { tokens } = &event {
        budgets::record_usage(entry.run.id, tokens).await?;
    }
    if let RunEvent::ApprovalRequested(ask) = &event {
        approvals::open(entry.run.id, ask.clone()).await?;
    }
    let data = json!({ "run_id": run_id, "message_id": entry.run.message_id, "sequence": sequence, "event": event });
    // The `ack` of a request frees the daemon to drop it, so the request is saved with its projection first.
    let closes = matches!(event, RunEvent::PartClosed { .. } | RunEvent::ApprovalRequested(_));
    if !finished && !closes && entry.saved_at.elapsed() < SAVE_EVERY {
        return Ok(Applied {
            delta: Some((entry.run.clone(), data)),
            ack: None,
        });
    }

    if !save(entry, finished.then_some(&event)).await? {
        live.forget(run_id);

        return gone(device, sequence, finished).await;
    }
    let (run, ack) = (entry.run.clone(), entry.applied);
    if finished {
        live.forget(run_id);
        release_held_and_dispatch(device.id).await?;
    }

    Ok(Applied {
        delta: Some((run, data)),
        ack: Some(ack),
    })
}

/// Saves the `Run`s that have unsaved events older than a second. Returns the `ack` of each.
pub async fn flush(live: &mut LiveRuns) -> laravel::Result<Vec<(i64, i64)>> {
    let due: Vec<i64> = live
        .0
        .iter()
        .filter(|(_, entry)| entry.dirty && entry.saved_at.elapsed() >= SAVE_EVERY)
        .map(|(run_id, _)| *run_id)
        .collect();

    let mut acks = Vec::new();
    for run_id in due {
        let Some(entry) = live.0.get_mut(&run_id) else { continue };
        let ack = entry.applied;
        if !save(entry, None).await? {
            live.forget(run_id);
        }
        acks.push((run_id, ack));
    }

    Ok(acks)
}

/// The daemon refused the `Run`.
pub async fn reject(device: &Device, run_id: i64, reason: RejectReason, detail: Option<String>) -> laravel::Result<()> {
    let device_id = db::transaction(async |_| {
        let Some(mut run) = Run::query()
            .filter(Run::id.eq(run_id))
            .lock_for_update()
            .first()
            .await?
        else {
            tracing::warn!(run_id, "the daemon rejected a Run that does not exist");
            return Ok(None);
        };
        let Some(agent) = agent_of(device, &run).await? else {
            tracing::warn!(
                run_id,
                device_id = device.id,
                "the daemon rejected a Run of another Device"
            );
            return Ok(None);
        };
        if run.status != RunStatus::Running {
            return Ok(None);
        }

        let before = activity(agent.id).await?;
        if run.stopping {
            let cause = run.cause.unwrap_or(RunCause::Member);
            stop_now(&mut run, cause).await?;
        } else if reason == RejectReason::RootBusy {
            update!(run {
                status: RunStatus::Queued,
                wait_reason: WaitReason::RootBusy,
                held: true,
                started_at: None::<Timestamp>,
                root: None::<String>,
                parts: Json(Vec::<ProjectedPart>::new()),
                last_event_sequence: 0,
            })
            .await?;
        } else if reason == RejectReason::SessionLost {
            let mut session = session_of(&run, &agent).await?;
            update!(session {
                native_session_id: None::<String>,
                reseed: true,
                version: session.version + 1,
            })
            .await?;
            update!(run {
                status: RunStatus::Queued,
                wait_reason: None::<WaitReason>,
                held: false,
                started_at: None::<Timestamp>,
                root: None::<String>,
                parts: Json(Vec::<ProjectedPart>::new()),
                last_event_sequence: 0,
            })
            .await?;
        } else {
            let root = run.root.clone().unwrap_or_else(|| agent.root.clone());
            update!(run {
                status: RunStatus::Failed,
                error: rejection_error(reason, &root, agent.cli, detail.as_deref()),
                finished_at: laravel::now(),
            })
            .await?;
            run_alerts::announce_end(&run).await?;
            task_worktrees::after_run(&run).await?;
        }
        approvals::cancel(run.id).await?;
        publish_run(&agent, &run).await?;
        publish_activity(&agent, before).await?;

        Ok((run.status != RunStatus::Queued || reason == RejectReason::SessionLost).then_some(device.id))
    })
    .await?;

    if let Some(device_id) = device_id {
        dispatch(device_id).await?;
    }

    Ok(())
}

/// For each `Run` the daemon says it holds, the last event sequence that the database has. `Run`s of other `Device`s are left out.
pub async fn saved_sequences(device_id: i64, claimed: &[LiveRun]) -> laravel::Result<Vec<LiveRun>> {
    let ids: Vec<i64> = claimed.iter().map(|live| live.run_id).collect();

    Ok(runs_of_device(device_id, &ids)
        .await?
        .into_iter()
        .map(|run| LiveRun {
            run_id: run.id,
            last_sequence: run.last_event_sequence,
        })
        .collect())
}

/// The `Run`s among `ids` whose `DeviceGrant` ([`Run::grant_id`]) is on the `Device`.
pub(crate) async fn runs_of_device(device_id: i64, ids: &[i64]) -> laravel::Result<Vec<Run>> {
    let runs = Run::query().filter(Run::id.is_in(ids)).get().await?;
    let agent_ids: Vec<i64> = runs.iter().map(|run| run.agent_id).collect();
    let agents: HashMap<i64, Agent> = Agent::query()
        .filter(Agent::id.is_in(&agent_ids))
        .get()
        .await?
        .into_iter()
        .map(|agent| (agent.id, agent))
        .collect();
    let grants: HashSet<i64> = grant_ids_of(device_id).await?.into_iter().collect();

    Ok(runs
        .into_iter()
        .filter(|run| {
            agents
                .get(&run.agent_id)
                .and_then(|agent| run.grant_id(agent))
                .is_some_and(|grant_id| grants.contains(&grant_id))
        })
        .collect())
}

/// The reason comes before the folder: a short place cuts the end of the text, and the folder can be long.
fn rejection_error(reason: RejectReason, root: &str, cli: AgentCli, detail: Option<&str>) -> String {
    match reason {
        RejectReason::RootOutside => format!("a pasta está fora dos DeviceRoots do Device: {root}"),
        RejectReason::RootMissing => format!("a pasta não existe no Device: {root}"),
        RejectReason::CliUnavailable => format!("o {} não está disponível no Device", cli.as_str()),
        RejectReason::WorktreeFailed => match detail {
            Some(detail) => format!("não criei o worktree da Task no Device: {detail}"),
            None => "não criei o worktree da Task no Device".to_owned(),
        },
        RejectReason::RootBusy | RejectReason::SessionLost | RejectReason::Unknown => {
            "o Device recusou o Run".to_owned()
        }
    }
}

/// The daemon started the CLI in `root`. With a stale base, the `Thread` of the `Task` says so; the sequence check of
/// `apply` keeps a repeated event from saying it twice.
async fn record_workdir(run: &mut Run, device_name: &str, root: &str, stale_base: bool) -> laravel::Result<()> {
    update!(run {
        workdir: Some(root.to_owned())
    })
    .await?;
    if !stale_base {
        return Ok(());
    }
    let Some(task) = tasks::of_channel(run.channel_id).await? else {
        return Ok(());
    };

    db::transaction(async |_| {
        let mut thread = lock(task.channel_id).await?;
        notice(
            &mut thread,
            &Notice::TaskWorktreeStaleBase {
                device: device_name.to_owned(),
            },
        )
        .await
    })
    .await
}

/// The entry of the `Run`, loaded on its first event. `None` when the `Run` is not of this `Device`.
async fn load<'a>(device: &Device, live: &'a mut LiveRuns, run_id: i64) -> laravel::Result<Option<&'a mut Live>> {
    if let Entry::Vacant(slot) = live.0.entry(run_id) {
        let Some(run) = Run::find(run_id).await? else {
            tracing::warn!(run_id, "the daemon sent an event of a Run that does not exist");
            return Ok(None);
        };
        if agent_of(device, &run).await?.is_none() {
            tracing::warn!(
                run_id,
                device_id = device.id,
                "the daemon sent an event of a Run of another Device"
            );
            return Ok(None);
        }
        slot.insert(Live {
            parts: run.parts.0.clone(),
            applied: run.last_event_sequence,
            saved: run.last_event_sequence,
            saved_at: Instant::now(),
            dirty: false,
            run,
        });
    }

    Ok(live.0.get_mut(&run_id))
}

/// The `Agent` of the `Run`, when the `DeviceGrant` of the `Run` ([`Run::grant_id`]) is on `device`.
async fn agent_of(device: &Device, run: &Run) -> laravel::Result<Option<Agent>> {
    let agent = Agent::find_or_fail(run.agent_id).await?;

    Ok((device_of(run, &agent).await? == Some(device.id)).then_some(agent))
}

/// The `Run` already ended on the server: the daemon may drop the event. A `finished` still frees the `Device`.
async fn gone(device: &Device, sequence: i64, finished: bool) -> laravel::Result<Applied> {
    if finished {
        release_held_and_dispatch(device.id).await?;
    }

    Ok(Applied {
        delta: None,
        ack: Some(sequence),
    })
}

/// Writes the projection and, for a `finished` event, ends the `Run`. `false` when the `Run` is no longer `Running` on the
/// server; then nothing is written.
async fn save(entry: &mut Live, finish: Option<&RunEvent>) -> laravel::Result<bool> {
    let completes = matches!(
        finish,
        Some(RunEvent::Finished {
            result: FinishResult::Completed,
            ..
        })
    );
    let saved = db::transaction(async |tx| {
        if completes {
            lock_chain(&entry.run, &joined_text(&entry.parts)).await?;
        }
        let mut run = Run::query()
            .filter(Run::id.eq(entry.run.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if run.status != RunStatus::Running {
            return Ok(None);
        }

        let mut message = Message::find_or_fail(run.message_id).await?;
        let forgotten = message.deleted_at.is_some();
        if forgotten {
            entry.parts.clear();
        }
        message_changes::forget_deleted(&mut entry.parts).await?;
        update!(run {
            parts: Json(entry.parts.clone()),
            last_event_sequence: entry.applied,
        })
        .await?;
        let text = joined_text(&entry.parts);
        update!(message { body: text.clone() }).await?;
        if finish.is_some() {
            mentions::record(message.id, &text).await?;
        }

        if let Some(RunEvent::Finished {
            result,
            exit_code,
            error,
            tokens,
            stderr,
        }) = finish
        {
            let agent = Agent::find_or_fail(run.agent_id).await?;
            let before = activity(agent.id).await?;
            let (status, cause, error) = match result {
                FinishResult::Completed => (RunStatus::Completed, None, None),
                FinishResult::Stopped => (RunStatus::Stopped, run.cause.or(Some(RunCause::Member)), None),
                FinishResult::Failed => (RunStatus::Failed, None, error.as_ref().map(|error| truncated(error))),
                FinishResult::Unknown => (
                    RunStatus::Failed,
                    None,
                    Some("resultado desconhecido do daemon".to_owned()),
                ),
            };
            update!(run {
                status: status,
                cause: cause,
                error: error.filter(|_| !forgotten),
                stderr: stderr.as_deref().filter(|_| !forgotten).map(stderr_tail),
                exit_code: *exit_code,
                input_tokens: count(tokens.input),
                cache_write_tokens: count(tokens.cache_write),
                cache_read_tokens: count(tokens.cache_read),
                output_tokens: count(tokens.output),
                finished_at: laravel::now(),
                stopping: false,
            })
            .await?;
            run_alerts::announce_end(&run).await?;
            task_worktrees::after_run(&run).await?;
            approvals::cancel(run.id).await?;
            if status == RunStatus::Completed {
                schedule_pushes(&message).await?;
                let mut conversation = lock(run.channel_id).await?;
                // The `Handoff` first: a mention of the next `Agent` then joins the `Run` the `Handoff` queued.
                let mut devices: Vec<i64> = tasks::finish(tx, &run, &mut conversation).await?.into_iter().collect();
                devices.extend(trigger_from_agent(tx, &mut conversation, &message, &mut run).await?);
                tx.after_commit(|| async move {
                    for device_id in devices {
                        if let Err(error) = dispatch(device_id).await {
                            tracing::error!(%error, device_id, "couldn't dispatch the Runs of the Device");
                        }
                    }

                    Ok(())
                })
                .await?;
            }
            publish_run(&agent, &run).await?;
            publish_activity(&agent, before).await?;
        }

        Ok(Some(run))
    })
    .await?;

    let Some(run) = saved else { return Ok(false) };
    entry.run = run;
    entry.saved = entry.applied;
    entry.saved_at = Instant::now();
    entry.dirty = false;

    Ok(true)
}

/// The `Run` started: it records how its native session began and, when the `Session` has not changed since the `Run`
/// began, makes that session the one to resume and its input what the `Agent` has read. The daemon may send `started`
/// again after a reconnect, which leaves the same state.
async fn record_session(run_id: i64, native_session_id: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut run = Run::query()
            .filter(Run::id.eq(run_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let (Some(sequence), RunStatus::Running) = (run.input_sequence, run.status) else {
            return Ok(());
        };

        let agent = Agent::find_or_fail(run.agent_id).await?;
        let mut session = session_of(&run, &agent).await?;
        // A resume the CLI turned into a new session never got the context, so the next `Run` brings it. A repeated
        // `started` must find it again: `resumed_session_id` does not change during the `Run`, `session_start` does.
        let lost = run
            .resumed_session_id
            .as_deref()
            .is_some_and(|resumed| resumed != native_session_id);
        let session_start = if lost {
            SessionStart::Fresh
        } else {
            run.session_start.unwrap_or(SessionStart::Fresh)
        };
        update!(run {
            session_start: session_start
        })
        .await?;
        // A reset or a root change after the `Run` began moved the version: its id belongs to a session that is gone.
        if run.session_version == Some(session.version) {
            update!(session {
                native_session_id: native_session_id.to_owned(),
                native_root: run.workdir.clone().or_else(|| run.root.clone()),
                last_sequence: sequence,
                reseed: false,
                has_started: true,
                memory_revision: if lost { None } else { run.memory_revision },
                // Kept on a lost resume: the new session got this input, so a removal still has to be told to it.
                instructions_revision: run.instructions_revision.unwrap_or(0),
                resume_lost: lost,
            })
            .await?;
        } else {
            update!(session { has_started: true }).await?;
        }
        publish_run(&Agent::find_or_fail(run.agent_id).await?, &run).await?;

        Ok(())
    })
    .await
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}

fn truncated(error: &str) -> String {
    error.chars().take(500).collect()
}

/// The last 8 KB of the `stderr`, cut at a character: the bound holds even when a daemon sends more.
fn stderr_tail(stderr: &str) -> String {
    const KEPT: usize = 8192;
    let cut = stderr.ceil_char_boundary(stderr.len().saturating_sub(KEPT));
    stderr[cut..].to_owned()
}

/// The `text` parts, in order, with an empty line between them.
pub(crate) fn joined_text(parts: &[ProjectedPart]) -> String {
    parts
        .iter()
        .filter_map(|projected| match &projected.part {
            Part::Text { text } => Some(text.as_str()),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn project(parts: &mut Vec<ProjectedPart>, event: &RunEvent) {
    match event {
        RunEvent::PartOpened { index, part } => put(parts, *index, part, true),
        RunEvent::PartClosed { index, part } => put(parts, *index, part, false),
        RunEvent::PartDelta { index, text } => {
            if let Some(ProjectedPart {
                part: Part::Text { text: current } | Part::Reasoning { text: current },
                ..
            }) = parts.get_mut(*index as usize)
            {
                current.push_str(text);
            }
        }
        RunEvent::PlanUpdated { index, items } => {
            let items = Part::Plan { items: items.clone() };
            match parts.get_mut(*index as usize) {
                Some(
                    projected @ ProjectedPart {
                        part: Part::Plan { .. },
                        ..
                    },
                ) => projected.part = items,
                None => put(parts, *index, &items, true),
                Some(_) => {}
            }
        }
        RunEvent::Finished { .. } => {
            for projected in parts {
                projected.open = false;
                if let Part::Tool { state, .. } = &mut projected.part
                    && *state == ToolState::Running
                {
                    *state = ToolState::Failed;
                }
            }
        }
        RunEvent::Started { .. }
        | RunEvent::Workdir { .. }
        | RunEvent::ApprovalRequested(_)
        | RunEvent::UsageUpdated { .. }
        | RunEvent::Unknown => {}
    }
}

/// Puts the part at `index`. A gap in the indexes becomes `unknown` parts, so the later indexes stay aligned.
fn put(parts: &mut Vec<ProjectedPart>, index: u32, part: &Part, open: bool) {
    let index = index as usize;
    while parts.len() < index {
        parts.push(ProjectedPart {
            part: Part::Unknown,
            open: false,
        });
    }
    let mut part = part.clone();
    match &mut part {
        Part::Tool { state, .. } if *state == ToolState::Unknown => *state = ToolState::Completed,
        Part::Plan { items } => items
            .iter_mut()
            .filter(|item| item.state == PlanState::Unknown)
            .for_each(|item| item.state = PlanState::Pending),
        _ => {}
    }
    let projected = ProjectedPart { part, open };
    if index < parts.len() {
        parts[index] = projected;
    } else {
        parts.push(projected);
    }
}

/// The activity of each `Agent` of the `Workspace` that has an active `Run`. Missing `Agent`s are idle.
pub async fn activities(workspace_id: i64) -> laravel::Result<HashMap<i64, AgentActivity>> {
    let runs = Run::query()
        .has_where(Run::agent, Agent::workspace_id.eq(workspace_id))
        .filter(Run::status.is_in(ACTIVE))
        .get()
        .await?;

    Ok(fold_activity(&runs, &pending_counts(&ids_of(&runs)).await?))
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

fn ids_of(runs: &[Run]) -> Vec<i64> {
    runs.iter().map(|run| run.id).collect()
}

/// `awaiting` holds the `Run`s with a `Pending` request. Priority: awaiting approval, running, queued.
fn fold_activity(runs: &[Run], awaiting: &HashMap<i64, i64>) -> HashMap<i64, AgentActivity> {
    let mut activities = HashMap::new();
    for run in runs {
        let seen = activities.entry(run.agent_id).or_insert(AgentActivity::Idle);
        let here = match run.status {
            _ if awaiting.contains_key(&run.id) => AgentActivity::AwaitingApproval,
            RunStatus::Running => AgentActivity::Running,
            _ => AgentActivity::Queued,
        };
        *seen = match (here, *seen) {
            (AgentActivity::AwaitingApproval, _) | (_, AgentActivity::AwaitingApproval) => {
                AgentActivity::AwaitingApproval
            }
            (AgentActivity::Running, _) | (_, AgentActivity::Running) => AgentActivity::Running,
            _ => AgentActivity::Queued,
        };
    }

    activities
}

pub(crate) async fn activity(agent_id: i64) -> laravel::Result<AgentActivity> {
    let runs = Run::query()
        .filter(Run::agent_id.eq(agent_id) & Run::status.is_in(ACTIVE))
        .get()
        .await?;

    Ok(fold_activity(&runs, &pending_counts(&ids_of(&runs)).await?)
        .get(&agent_id)
        .copied()
        .unwrap_or(AgentActivity::Idle))
}

/// The `Session` of the `Run`, locked: the one of its scope and, for the `Maestro`, of its origin `Member`. It creates
/// the `Session` when it is missing, as for a `Member` removed after the queue.
async fn session_of(run: &Run, agent: &Agent) -> laravel::Result<AgentSession> {
    let key = run_origin::session_key(run, agent).await?;
    ensure_session(agent, run.channel_id, key).await?;
    AgentSession::query()
        .filter(
            AgentSession::agent_id.eq(run.agent_id)
                & AgentSession::channel_id.eq(run.channel_id)
                & AgentSession::origin_member_id.eq(key),
        )
        .lock_for_update()
        .first_or_fail()
        .await
}

/// The `Session` of the `Agent` in the scope, for the origin `key` (always 0 but for the `Maestro`), exists.
async fn ensure_session(agent: &Agent, channel_id: i64, key: i64) -> laravel::Result<()> {
    let (agent_id, now) = (agent.id, laravel::now());
    db::query!(
        "INSERT INTO agent_sessions (agent_id, channel_id, origin_member_id, last_sequence, created_at, updated_at)
         VALUES ({agent_id}, {channel_id}, {key}, 0, {now}, {now})
         ON CONFLICT (agent_id, channel_id, origin_member_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}

pub(crate) async fn add_trigger(tx: &mut AnyTransaction<'_>, run: &Run, trigger: &Message) -> laravel::Result<()> {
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

async fn start_runs(device_id: i64, release: bool) -> laravel::Result<Vec<ServerMessage>> {
    let device = Device::query()
        .filter(Device::id.eq(device_id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    if release {
        db::query!(
            "UPDATE runs SET held = false
             WHERE held AND agent_id IN (
                 SELECT agents.id FROM agents
                 JOIN device_grants ON device_grants.id = agents.device_grant_id
                 WHERE device_grants.device_id = {device_id}
             )"
        )
        .update()
        .await?;
    }
    let owned = Agent::query()
        .with(Agent::device_grant)
        .has_where(Agent::device_grant, DeviceGrant::device_id.eq(device_id))
        .get()
        .await?;
    let owned_ids: Vec<i64> = owned.iter().map(|agent| agent.id).collect();
    let maestro_ids: HashSet<i64> = owned
        .iter()
        .filter(|agent| agent.is_maestro)
        .map(|agent| agent.id)
        .collect();
    let active: HashMap<i64, (&Agent, &DeviceGrant)> = owned
        .iter()
        .filter(|agent| !agent.is_paused())
        .filter_map(|agent| {
            let grant = agent.device_grant.as_ref()?;
            grant.revoked_at.is_none().then_some((agent.id, (agent, grant)))
        })
        .collect();
    let active_ids: Vec<i64> = active.keys().copied().collect();

    // The `Run`s in progress on this `Device`, by the `DeviceGrant` they started with: they hold roots and count for
    // the cap, also when their `Agent` is bound elsewhere now.
    let grant_ids = grant_ids_of(device_id).await?;
    let running = Run::query()
        .filter(Run::status.eq(RunStatus::Running) & Run::device_grant_id.is_in(&grant_ids))
        .get()
        .await?;
    // ADR 0002 across `Device`s: a `Session` whose `Agent` changed binding waits for its `Run` still on the old `Device`.
    let running_elsewhere = Run::query()
        .filter(Run::status.eq(RunStatus::Running) & Run::agent_id.is_in(&owned_ids))
        .get()
        .await?;
    let queued = Run::query()
        .filter(Run::status.eq(RunStatus::Queued) & Run::agent_id.is_in(&active_ids))
        .order_by(Run::triggered_at)
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await?;
    // The class of a `Run` in the lock of the roots: its `Task`, or `None`. A `Device` that does not know the
    // `TaskWorktree` runs every `Run` on the root, so all of them are in one class.
    let channel_ids: Vec<i64> = running.iter().chain(&queued).map(|run| run.channel_id).collect();
    let task_of: HashMap<i64, i64> = if device.knows_task_worktrees() {
        Task::query()
            .filter(Task::channel_id.is_in(&channel_ids))
            .get()
            .await?
            .into_iter()
            .map(|task| (task.channel_id, task.id))
            .collect()
    } else {
        HashMap::new()
    };
    let mut running_per_grant: HashMap<i64, i32> = HashMap::new();
    for grant_id in running.iter().filter_map(|run| run.device_grant_id) {
        *running_per_grant.entry(grant_id).or_default() += 1;
    }
    // A `Session` is the `Agent` in the conversation; the `Maestro` has one per origin `Member` (0 without origin).
    let session_slot = |run: &Run| {
        let origin = match maestro_ids.contains(&run.agent_id) {
            true => run.origin_member_id.unwrap_or(0),
            false => 0,
        };
        (run.agent_id, run.channel_id, origin)
    };
    let mut sessions_blocked: HashSet<(i64, i64, i64)> =
        running.iter().chain(&running_elsewhere).map(session_slot).collect();
    let mut roots_blocked: Vec<(Option<i64>, String)> = running
        .into_iter()
        .filter_map(|run| Some((task_of.get(&run.channel_id).copied(), run.root?)))
        .collect();
    let mut before = HashMap::new();
    for run in &queued {
        if let Entry::Vacant(slot) = before.entry(run.agent_id) {
            slot.insert(activity(run.agent_id).await?);
        }
    }

    let queued_channel_ids: Vec<i64> = queued.iter().map(|run| run.channel_id).collect();
    let root_of: HashMap<i64, i64> = Channel::query()
        .filter(Channel::id.is_in(&queued_channel_ids))
        .get()
        .await?
        .iter()
        .map(|channel| (channel.id, channel.root_id()))
        .collect();
    let root_ids: Vec<i64> = root_of.values().copied().collect();
    let channel_roots: HashMap<i64, String> = ChannelRoot::query()
        .filter(ChannelRoot::channel_id.is_in(&root_ids) & ChannelRoot::device_id.eq(device_id))
        .get()
        .await?
        .into_iter()
        .map(|root| (root.channel_id, root.folder))
        .collect();

    let mut starts = Vec::new();
    for mut run in queued {
        let (agent, grant) = active[&run.agent_id];
        let root = root_of
            .get(&run.channel_id)
            .and_then(|root_id| channel_roots.get(root_id))
            .filter(|folder| grant.folders.0.iter().any(|granted| contains(granted, folder)))
            .unwrap_or(&agent.root)
            .clone();
        let task_id = task_of.get(&run.channel_id).copied();
        let slot = session_slot(&run);
        let reason = if device.state != DeviceState::Online {
            Some(WaitReason::DeviceOffline)
        } else if sessions_blocked.contains(&slot) {
            Some(WaitReason::SessionBusy)
        } else if run.held
            || roots_blocked
                .iter()
                .any(|(class, held)| *class == task_id && overlaps(&root, held))
        {
            Some(WaitReason::RootBusy)
        } else if grant
            .run_cap
            .is_some_and(|cap| running_per_grant.get(&grant.id).copied().unwrap_or(0) >= cap)
        {
            Some(WaitReason::CapReached)
        } else {
            None
        };
        sessions_blocked.insert(slot);
        roots_blocked.push((task_id, root.clone()));
        if reason.is_none() {
            *running_per_grant.entry(grant.id).or_default() += 1;
        }

        match reason {
            Some(reason) if run.wait_reason != Some(reason) => {
                update!(run { wait_reason: reason }).await?;
                publish_run(agent, &run).await?;
            }
            Some(_) => {}
            None => {
                let autonomy = agent.autonomy.effective(grant.autonomy_cap);
                update!(run {
                    status: RunStatus::Running,
                    started_at: laravel::now(),
                    cli: agent.cli,
                    model: agent.model.clone(),
                    root: root.clone(),
                    device_id: Some(device_id),
                    device_grant_id: Some(grant.id),
                    autonomy: autonomy,
                    wait_reason: None::<WaitReason>,
                })
                .await?;
                // Computed again: a `Member` removed since the queue takes the `Run` to the `Session` without origin.
                let session = session_of(&run, agent).await?;
                let input = run_input::build(&run, &session).await?;
                let resume = session.native_session_id.clone().filter(|_| !session.reseed);
                let session_root = resume
                    .as_ref()
                    .filter(|_| device.knows_task_worktrees())
                    .map(|_| session.native_root.clone().unwrap_or_else(|| root.clone()));
                let session_start = match (session.reseed, &resume) {
                    (true, _) => SessionStart::Reseeded,
                    (false, None) => SessionStart::Fresh,
                    (false, Some(_)) => SessionStart::Resumed,
                };
                update!(run {
                    input_sequence: input.sequence,
                    memory_revision: input.memory_revision,
                    instructions_revision: input.instructions_revision,
                    session_version: session.version,
                    resumed_session_id: resume.clone(),
                    session_start: session_start,
                    first_in_session: !session.has_started,
                })
                .await?;
                publish_run(agent, &run).await?;
                starts.push(ServerMessage::RunStart {
                    run_id: run.id,
                    cli: agent.cli.as_str().to_owned(),
                    model: agent.model.clone(),
                    root,
                    native_session_id: resume,
                    task_id,
                    session_root,
                    input: input.text,
                    autonomy: autonomy.into(),
                    device_mcp: agent.device_mcp.0.clone(),
                    env: secrets_of(agent.id).await?,
                    attachments: input.attachments,
                });
            }
        }
    }

    for (agent_id, before) in before {
        publish_activity(active[&agent_id].0, before).await?;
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

async fn secrets_of(agent_id: i64) -> laravel::Result<Secrets> {
    let secrets = AgentSecret::query()
        .filter(AgentSecret::agent_id.eq(agent_id))
        .get()
        .await?;

    Ok(Secrets(
        secrets
            .iter()
            .map(|secret| (secret.name.clone(), secret.value.as_str().to_owned()))
            .collect(),
    ))
}

/// Inside a transaction, the event waits for the commit.
pub(crate) async fn publish_run(agent: &Agent, run: &Run) -> laravel::Result<()> {
    if run.task_entry.is_some() {
        tasks::publish_thread(run.channel_id).await?;
    }
    RunUpdated {
        workspace_id: agent.workspace_id,
        payload: payload_of(run, pending_count(run.id).await?).await?,
        recipient_user_ids: recipient_user_ids(run.channel_id).await?,
    }
    .dispatch()
    .await
}

/// Tells the `Workspace` when the activity of the `Agent` is not what it was in `before`.
pub(crate) async fn publish_activity(agent: &Agent, before: AgentActivity) -> laravel::Result<()> {
    let activity = activity(agent.id).await?;
    if activity == before {
        return Ok(());
    }

    AgentUpdated {
        workspace_id: agent.workspace_id,
        agent_id: agent.id,
        name: agent.name.clone(),
        kit: agent.kit(),
        paused: agent.is_paused(),
        activity,
        recipient_user_ids: active_user_ids(agent.workspace_id).await?,
    }
    .dispatch()
    .await
}

const AWAY_AFTER_MINUTES: i64 = 10;

/// Runs inside the `hello` transaction, which holds the lock of `device`. A `Running` `Run` of the `Device` that the daemon
/// does not report, and that started before the `hello` arrived, lost its process. Returns the reported `Run`s that are not
/// `Running` on the server: the caller sends them `run.stop` after the commit.
pub(crate) async fn reconcile(device: &Device, live: &[LiveRun], hello_at: Timestamp) -> laravel::Result<Vec<i64>> {
    let running = running_on(device.id).await?;
    let reported: HashSet<i64> = live.iter().map(|live| live.run_id).collect();
    let running_ids: HashSet<i64> = running.iter().map(|run| run.id).collect();
    let lost: Vec<Run> = running
        .into_iter()
        .filter(|run| !reported.contains(&run.id) && run.started_at.is_some_and(|at| at < hello_at))
        .collect();
    end_runs(lost, RunStatus::Interrupted, Some(RunCause::ProcessLost)).await?;

    Ok(live
        .iter()
        .map(|live| live.run_id)
        .filter(|run_id| !running_ids.contains(run_id))
        .collect())
}

/// Interrupts the `Running` `Run`s of the `Device`s that have been `Offline` for more than 10 minutes.
pub async fn interrupt_away() -> laravel::Result<()> {
    let cutoff = Timestamp::from(laravel::now() - AWAY_AFTER_MINUTES.minutes());
    let away = Device::query()
        .filter(Device::state.eq(DeviceState::Offline) & Device::offline_since.lt(cutoff))
        .order_by(Device::id)
        .get()
        .await?;

    for device in away {
        let interrupted = db::transaction(async |_| {
            let device = Device::query()
                .filter(Device::id.eq(device.id))
                .lock_for_update()
                .first_or_fail()
                .await?;
            if device.state != DeviceState::Offline || device.offline_since.is_none_or(|since| since >= cutoff) {
                return Ok(false);
            }
            let running = running_on(device.id).await?;
            let any = !running.is_empty();
            end_runs(running, RunStatus::Interrupted, Some(RunCause::DeviceAway)).await?;

            Ok(any)
        })
        .await?;
        if interrupted {
            dispatch(device.id).await?;
        }
    }

    Ok(())
}

/// These `DeviceGrant`s ended, and their `Agent`s are paused or without a `Device`. Every `Queued` or `Running` `Run` of
/// those `Agent`s stops now, with no `stopping` step, and so does a `Run` that started on one of the `DeviceGrant`s for an
/// `Agent` bound elsewhere since. The caller holds the lock of the `Device`. Returns the `Run`s that were `Running`: the
/// daemon still has their processes.
pub(crate) async fn stop_for_revocation(agent_ids: &[i64], grant_ids: &[i64]) -> laravel::Result<Vec<Run>> {
    let active = Run::query()
        .filter((Run::agent_id.is_in(agent_ids) | Run::device_grant_id.is_in(grant_ids)) & Run::status.is_in(ACTIVE))
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await?;
    let was_running = active
        .iter()
        .filter(|run| run.status == RunStatus::Running)
        .cloned()
        .collect();
    end_runs(active, RunStatus::Stopped, Some(RunCause::Member)).await?;

    Ok(was_running)
}

/// Every `Queued` or `Running` `Run` in these conversations stops now, as in [`stop_for_revocation`]. The caller holds
/// the lock of the `Device`s of their `Agent`s. Returns the `Run`s that were `Running`.
pub(crate) async fn stop_in_conversations(conversation_ids: &[i64]) -> laravel::Result<Vec<Run>> {
    let active = Run::query()
        .filter(Run::channel_id.is_in(conversation_ids) & Run::status.is_in(ACTIVE))
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await?;
    let was_running = active
        .iter()
        .filter(|run| run.status == RunStatus::Running)
        .cloned()
        .collect();
    end_runs(active, RunStatus::Stopped, Some(RunCause::Member)).await?;

    Ok(was_running)
}

/// The `Task` leaves its `Column`, is paused, or its `Column` changes who answers: every `Queued` or `Running` `Run` of its `Thread` stops now. The caller holds the locks
/// of the `Thread`. Returns the `Run`s that were `Running`.
// shortcut: no `Device` lock, so a `run.stop` can pass a `run.start` of the same instant; the next `hello` stops it.
pub(crate) async fn stop_for_task(thread_id: i64, cause: RunCause) -> laravel::Result<Vec<Run>> {
    let active = Run::query()
        .filter(Run::channel_id.eq(thread_id) & Run::status.is_in(ACTIVE))
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await?;
    let was_running = active
        .iter()
        .filter(|run| run.status == RunStatus::Running)
        .cloned()
        .collect();
    end_runs(active, RunStatus::Stopped, Some(cause)).await?;

    Ok(was_running)
}

/// `message_id` was deleted: every `Queued` `Run` whose triggers are all deleted now stops, as when a `Member` stops it.
/// The caller holds the lock of the conversation and has marked the `Message` deleted.
pub(crate) async fn stop_without_trigger(message_id: i64) -> laravel::Result<()> {
    let run_ids: Vec<i64> = RunTrigger::query()
        .filter(RunTrigger::message_id.eq(message_id))
        .get()
        .await?
        .into_iter()
        .map(|trigger| trigger.run_id)
        .collect();
    let queued = Run::query()
        .filter(Run::id.is_in(&run_ids) & Run::status.eq(RunStatus::Queued))
        .order_by(Run::id)
        .lock_for_update()
        .get()
        .await?;
    let mut orphaned = Vec::new();
    for run in queued {
        let run_id = run.id;
        let live = db::query!(
            "SELECT count(*) FROM run_triggers t JOIN messages m ON m.id = t.message_id
             WHERE t.run_id = {run_id} AND m.deleted_at IS NULL"
        )
        .scalar::<i64>()
        .await?
        .unwrap_or(0);
        if live == 0 {
            orphaned.push(run);
        }
    }

    end_runs(orphaned, RunStatus::Stopped, Some(RunCause::Member)).await
}

/// Tells the daemons, after the commit, to kill the processes of these `Run`s.
pub(crate) async fn stop_in_daemons(tx: &mut AnyTransaction<'_>, runs: &[Run]) -> laravel::Result<()> {
    let mut targets = Vec::with_capacity(runs.len());
    for run in runs {
        let agent = Agent::find_or_fail(run.agent_id).await?;
        if let Some(device_id) = device_of(run, &agent).await? {
            targets.push((device_id, run.id));
        }
    }
    if targets.is_empty() {
        return Ok(());
    }

    tx.after_commit(|| async move {
        let hub = laravel::resolve::<DeviceHub>().await?;
        for (device_id, run_id) in targets {
            hub.send(device_id, ServerMessage::RunStop { run_id });
        }

        Ok(())
    })
    .await
}

/// The `Run` for its "Detalhes do `Run`" panel. A `Firing` is the `Run` of a `Routine`; a `Task` trigger is a notice that
/// moved the `Task`; any other trigger is a `Message`.
pub async fn details(run: &Run) -> laravel::Result<RunDetails> {
    let trigger = trigger_kinds(std::slice::from_ref(run))
        .await?
        .remove(&run.id)
        .unwrap_or(RunTriggerKind::Message);

    let block = retry_outlooks(&[run])
        .await?
        .remove(&run.id)
        .and_then(|outlook| outlook.block);
    let last_retry = last_retries(&[run.id]).await?.remove(&run.id);

    Ok(RunDetails::new(run, trigger, block, last_retry))
}

/// What started each `Run`, read in two queries for all of them.
pub async fn trigger_kinds(runs: &[Run]) -> laravel::Result<HashMap<i64, RunTriggerKind>> {
    let run_ids: Vec<i64> = runs.iter().map(|run| run.id).collect();
    let triggers = RunTrigger::query()
        .filter(RunTrigger::run_id.is_in(&run_ids))
        .get()
        .await?;
    let message_ids: Vec<i64> = triggers.iter().map(|trigger| trigger.message_id).collect();
    let noticed: HashSet<i64> = Message::query()
        .filter(Message::id.is_in(&message_ids) & Message::notice.is_not_null())
        .get()
        .await?
        .into_iter()
        .map(|message| message.id)
        .collect();
    let noticed_runs: HashSet<i64> = triggers
        .iter()
        .filter(|trigger| noticed.contains(&trigger.message_id))
        .map(|trigger| trigger.run_id)
        .collect();

    Ok(runs
        .iter()
        .map(|run| {
            let kind = match (run.routine_id, noticed_runs.contains(&run.id)) {
                (Some(_), _) => RunTriggerKind::Firing,
                (None, true) => RunTriggerKind::Task,
                (None, false) => RunTriggerKind::Message,
            };

            (run.id, kind)
        })
        .collect())
}

/// Stops every `Queued` or `Running` `Run` of the `Agent`, in every `Channel`.
pub async fn stop_all(agent: &Agent) -> laravel::Result<()> {
    let active = Run::query()
        .filter(Run::agent_id.eq(agent.id) & Run::status.is_in(ACTIVE))
        .order_by(Run::id)
        .get()
        .await?;
    for run in active {
        stop(&run).await?;
    }

    Ok(())
}

/// Ends each `Run` with `status` and `cause`, and tells the `Workspace` about the `Run`s and the activity of their `Agent`s.
/// The caller holds the lock of the `Run`s, and each `Run` is `Queued` or `Running`.
async fn end_runs(runs: Vec<Run>, status: RunStatus, cause: Option<RunCause>) -> laravel::Result<()> {
    let mut before = HashMap::new();
    for run in &runs {
        if let Entry::Vacant(slot) = before.entry(run.agent_id) {
            slot.insert(activity(run.agent_id).await?);
        }
    }

    for mut run in runs {
        let agent = Agent::find_or_fail(run.agent_id).await?;
        update!(run {
            status: status,
            cause: cause,
            finished_at: laravel::now(),
            wait_reason: None::<WaitReason>,
            stopping: false,
        })
        .await?;
        run_alerts::announce_end(&run).await?;
        task_worktrees::after_run(&run).await?;
        approvals::cancel(run.id).await?;
        publish_run(&agent, &run).await?;
    }

    for (agent_id, before) in before {
        publish_activity(&Agent::find_or_fail(agent_id).await?, before).await?;
    }

    Ok(())
}
