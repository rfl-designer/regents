use std::collections::HashMap;

use laravel::db::{self, AnyTransaction};
use laravel::prelude::*;

use crate::actions::budgets;
use crate::actions::messages::lock;
use crate::actions::routines;
use crate::actions::run_origin;
use crate::actions::runs::{Origin, add_trigger, create_run, dispatch};
use crate::actions::tasks;
use crate::models::{
    Agent, AgentChannelParticipant, Channel, LastRetry, Member, Message, RetryBlock, RetryOutlook, Run, RunPayload,
    RunStatus, RunTrigger,
};

/// Why a `Run` does not retry. The text is what the `Member` reads in the response.
#[derive(Debug, thiserror::Error)]
pub enum RetryError {
    #[error("Só dá para reexecutar um Run que falhou, foi interrompido ou foi parado.")]
    NotEnded,
    #[error("Este Agent está arquivado.")]
    Archived,
    #[error("Um Owner ou Admin precisa ligar o maestro a um Device.")]
    MaestroUnbound,
    #[error("@{0} está pausado.")]
    Paused(String),
    #[error("@{0} não participa mais desta conversa.")]
    NotPresent(String),
    #[error("A Task saiu da Column deste Run; ele não roda de novo.")]
    TaskLeft,
    #[error("A Task está pausada.")]
    TaskPaused,
    #[error("A Routine já tem um Run em aberto.")]
    RoutineOpen,
    #[error("@{0} já tem um Run em aberto nesta conversa.")]
    Open(String),
    #[error("A Message que pediu este Run foi apagada.")]
    TriggerDeleted,
    #[error("O Budget de @{0} está esgotado; o aviso está na conversa.")]
    BudgetExhausted(String),
}

/// Queues a new `Run` that retries `run`, with its own reply `Message` and the same triggers. `run` and its `Message` stay
/// as they are. The handler checks that the `Member` may mention the `Agent` in the conversation of `run`.
/// `member` asks for the retry: it is the origin of the new `Run` (Spec 4.2), so nobody repeats an action with the
/// permission of another `Member`.
pub async fn retry(run: &Run, member: &Member) -> laravel::Result<Result<Run, RetryError>> {
    if !retryable(run) {
        return Ok(Err(RetryError::NotEnded));
    }
    let triggers = triggers_of(run).await?;
    if triggers.is_empty() {
        return Ok(Err(RetryError::TriggerDeleted));
    }
    let (created, device_id) = match db::transaction(async |tx| queue(tx, run, &triggers, member).await).await? {
        Ok(queued) => queued,
        Err(refusal) => return Ok(Err(refusal)),
    };
    if let Err(error) = dispatch(device_id).await {
        tracing::error!(%error, device_id, "couldn't dispatch the Runs of the Device");
    }

    Ok(Ok(created))
}

/// Checks the state under the locks of the conversation and the `Agent`, then queues the retry. A refusal is `Ok`, so the
/// notice of an exhausted `Budget` still commits.
async fn queue(
    tx: &mut AnyTransaction<'_>,
    run: &Run,
    triggers: &[Message],
    member: &Member,
) -> laravel::Result<Result<(Run, i64), RetryError>> {
    let first = triggers.first().or_abort(500)?;
    let conversation = Channel::find_or_fail(run.channel_id).await?;
    let root = lock(conversation.root_id()).await?;
    let mut conversation = match conversation.id == root.id {
        true => root.clone(),
        false => lock(conversation.id).await?,
    };
    let agent = Agent::query()
        .filter(Agent::id.eq(run.agent_id))
        .lock_for_update()
        .first_or_fail()
        .await?;

    let origin_member_id = run_origin::origin_at_queue(first, None, None, None, Some(member)).await?;
    if let Some(refusal) = refusal_of(run, &root, &conversation, &agent, origin_member_id).await? {
        return Ok(Err(refusal));
    }
    if budgets::blocks(tx, &agent, &mut conversation).await?.is_some() {
        return Ok(Err(RetryError::BudgetExhausted(agent.name.clone())));
    }

    let (created, device_id) = Box::pin(create_run(
        tx,
        first,
        &agent,
        &mut conversation,
        Origin {
            cascade_id: run.cascade_id,
            task_entry: run.task_entry,
            routine_id: run.routine_id,
            retry_of: Some(run),
            origin_member_id,
        },
    ))
    .await?;
    for trigger in &triggers[1..] {
        add_trigger(tx, &created, trigger).await?;
    }

    Ok(Ok((created, device_id)))
}

/// The reason that `run` may not retry in `conversation`, if any. The checks write nothing.
async fn refusal_of(
    run: &Run,
    root: &Channel,
    conversation: &Channel,
    agent: &Agent,
    origin_member_id: Option<i64>,
) -> laravel::Result<Option<RetryError>> {
    if agent.is_archived() {
        return Ok(Some(RetryError::Archived));
    }
    if agent.is_paused() {
        return Ok(Some(RetryError::Paused(agent.name.clone())));
    }
    if agent.is_maestro && !agent.is_bound() {
        return Ok(Some(RetryError::MaestroUnbound));
    }
    let present = root.direct_agent_id == Some(agent.id)
        || AgentChannelParticipant::query()
            .filter(AgentChannelParticipant::channel_id.eq(root.id) & AgentChannelParticipant::agent_id.eq(agent.id))
            .exists()
            .await?;
    if !present {
        return Ok(Some(RetryError::NotPresent(agent.name.clone())));
    }
    if run.task_entry.is_some() {
        match tasks::of_thread(conversation).await? {
            Some((task, _)) if task.paused_at.is_some() => return Ok(Some(RetryError::TaskPaused)),
            Some((task, _)) if Some(task.entry) == run.task_entry => {}
            _ => return Ok(Some(RetryError::TaskLeft)),
        }
    }
    if let Some(routine_id) = run.routine_id
        && routines::has_open_run(routine_id).await?
    {
        return Ok(Some(RetryError::RoutineOpen));
    }
    // A second click waits too: the retry of this same `Run` may be running already.
    let retrying = Run::retry_of_id.eq(run.id) & Run::status.eq(RunStatus::Running);
    let mut open = Run::query().filter(
        Run::agent_id.eq(agent.id)
            & Run::channel_id.eq(conversation.id)
            & (Run::status.eq(RunStatus::Queued) | retrying),
    );
    // For the `Maestro`, only a `Run` of the same origin waits in the way: each `Member` has its own `Session`.
    if agent.is_maestro {
        open = match origin_member_id {
            Some(id) => open.filter(Run::origin_member_id.eq(id)),
            None => open.filter(Run::origin_member_id.is_null()),
        };
    }
    let open = open.exists().await?;

    Ok(open.then(|| RetryError::Open(agent.name.clone())))
}

/// The `Message`s that asked for `run` and still have their text.
async fn triggers_of(run: &Run) -> laravel::Result<Vec<Message>> {
    let ids: Vec<i64> = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(run.id))
        .order_by(RunTrigger::message_id)
        .get()
        .await?
        .into_iter()
        .map(|trigger| trigger.message_id)
        .collect();

    Message::query()
        .filter(Message::id.is_in(&ids) & Message::deleted_at.is_null())
        .order_by(Message::id)
        .get()
        .await
}

/// A `Run` that ended without completing.
fn retryable(run: &Run) -> bool {
    matches!(
        run.status,
        RunStatus::Failed | RunStatus::Interrupted | RunStatus::Stopped
    )
}

/// The payload of one `Run` with its retry, for the stream and the responses.
pub async fn payload_of(run: &Run, pending_approvals: i64) -> laravel::Result<RunPayload> {
    let outlooks = retry_outlooks(&[run]).await?;

    Ok(RunPayload::new(run, pending_approvals).with_retry(outlooks.get(&run.id)))
}

/// The [`RetryOutlook`] of each `Run` that retries another or that "Reexecutar" could retry, in one query. The order of the
/// blocks is the one of [`retry`], so the page and the refusal say the same reason.
pub async fn retry_outlooks(runs: &[&Run]) -> laravel::Result<HashMap<i64, RetryOutlook>> {
    let ids: Vec<i64> = runs
        .iter()
        .filter(|run| run.retry_of_id.is_some() || retryable(run))
        .map(|run| run.id)
        .collect();
    if ids.is_empty() {
        return Ok(HashMap::new());
    }
    let found: Vec<(i64, Option<i64>, bool, bool, bool, bool)> = db::query!(
        "SELECT ru.id,
                o.message_id,
                NOT EXISTS (SELECT 1 FROM run_triggers t JOIN messages m ON m.id = t.message_id
                            WHERE t.run_id = ru.id AND m.deleted_at IS NULL),
                a.archived_at IS NOT NULL,
                NOT (coalesce(r.direct_agent_id = a.id, FALSE)
                     OR EXISTS (SELECT 1 FROM agent_channel_participants p
                                WHERE p.channel_id = r.id AND p.agent_id = a.id)),
                ru.task_entry IS NOT NULL
                    AND NOT EXISTS (SELECT 1 FROM tasks k WHERE k.channel_id = ru.channel_id AND k.entry = ru.task_entry)
         FROM runs ru
         JOIN agents a ON a.id = ru.agent_id
         JOIN channels c ON c.id = ru.channel_id
         JOIN channels r ON r.id = coalesce(c.root_channel_id, c.id)
         LEFT JOIN runs o ON o.id = ru.retry_of_id
         WHERE ru.id IN ({...ids})"
    )
    .select_as::<(i64, Option<i64>, bool, bool, bool, bool)>()
    .await?;
    let mut outlooks: HashMap<i64, RetryOutlook> = found
        .into_iter()
        .map(|(id, of_message_id, deleted, archived, absent, left)| {
            let block = [
                (deleted, RetryBlock::TriggerDeleted),
                (archived, RetryBlock::Archived),
                (absent, RetryBlock::NotPresent),
                (left, RetryBlock::TaskLeft),
            ]
            .into_iter()
            .find_map(|(blocked, block)| blocked.then_some(block));

            (id, RetryOutlook { of_message_id, block })
        })
        .collect();
    for run in runs.iter().filter(|run| !retryable(run)) {
        if let Some(outlook) = outlooks.get_mut(&run.id) {
            outlook.block = None;
        }
    }

    Ok(outlooks)
}

/// The [`LastRetry`] of each `Run` that has one, by its id. A deleted reply leaves its `Run` as if nobody had retried, as
/// in the conversation.
pub async fn last_retries(run_ids: &[i64]) -> laravel::Result<HashMap<i64, LastRetry>> {
    if run_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let newest: Vec<(i64, i64)> = db::query!(
        "WITH RECURSIVE attempts (first_id, id) AS (
             SELECT ru.retry_of_id, ru.id
             FROM runs ru JOIN messages m ON m.id = ru.message_id
             WHERE ru.retry_of_id IN ({...run_ids}) AND m.deleted_at IS NULL
             UNION ALL
             SELECT a.first_id, ru.id
             FROM attempts a
             JOIN runs ru ON ru.retry_of_id = a.id
             JOIN messages m ON m.id = ru.message_id
             WHERE m.deleted_at IS NULL
         )
         SELECT first_id, max(id) FROM attempts GROUP BY first_id"
    )
    .select_as::<(i64, i64)>()
    .await?;
    let ids: Vec<i64> = newest.iter().map(|(_, id)| *id).collect();
    let mut retries = HashMap::new();
    for run in Run::query()
        .with(Run::channel)
        .filter(Run::id.is_in(&ids))
        .get()
        .await?
    {
        let last = LastRetry {
            message_id: run.message_id,
            status: run.status,
            finished_at: run.finished_at,
            href: run.channel.message_href(run.message_id).await?,
        };
        retries.insert(run.id, last);
    }

    Ok(newest
        .into_iter()
        .filter_map(|(first_id, id)| Some((first_id, retries.get(&id)?.clone())))
        .collect())
}
