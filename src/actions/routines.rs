use cronexpr::{Crontab, MakeTimestamp};
use laravel::db::{self, AnyTransaction};
use laravel::model::{Relation as _, create, update};
use laravel::time::{Dates, Timestamp, ToSpan};

use crate::actions::budgets;
use crate::actions::messages::{lock, notice, recipient_user_ids};
use crate::actions::runs::{create_run, dispatch};
use crate::actions::threads::find_or_create;
use crate::events::MessageCreated;
use crate::models::{
    Agent, Author, Channel, ConversationRef, DeviceGrant, FiringOutcome, Member, Message, MessagePayload, Routine,
    RoutineFiring, Run, RunStatus, Workspace,
};

/// The shortest gap between two hours of one cron, and how far ahead the check looks.
const MIN_INTERVAL_MINUTES: i64 = 15;
const CHECKED_HOURS: i64 = 48;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    #[error("A agenda precisa de 5 campos de cron válidos (minuto hora dia mês dia-da-semana).")]
    Syntax,
    #[error("O intervalo mínimo entre duas execuções é 15 minutos.")]
    TooFrequent,
}

/// `Ok` when `cron` has 5 valid fields and no two hours of the next 48 hours, in `timezone`, are closer than 15 minutes.
pub fn validate_cron(cron: &str, timezone: &str, from: Timestamp) -> Result<(), CronError> {
    let crontab = parse(cron, timezone)?;
    let end = from.checked_add(CHECKED_HOURS.hours()).map_err(|_| CronError::Syntax)?;
    let mut hours = times(&crontab, from).take_while(|hour| hour.as_ref().map_or(true, |hour| *hour <= end));
    let Some(mut previous) = hours.next().transpose()? else {
        return Ok(());
    };
    for hour in hours {
        let hour = hour?;
        if hour.duration_since(previous).as_secs() < MIN_INTERVAL_MINUTES * 60 {
            return Err(CronError::TooFrequent);
        }
        previous = hour;
    }

    Ok(())
}

/// The next `count` hours of `cron` after `from`, in order.
pub fn upcoming(cron: &str, timezone: &str, from: Timestamp, count: usize) -> Result<Vec<Timestamp>, CronError> {
    times(&parse(cron, timezone)?, from).take(count).collect()
}

/// The first hour of `cron` after `from`: the hours that passed before it are never caught up.
pub fn next_after(cron: &str, timezone: &str, from: Timestamp) -> Result<Timestamp, CronError> {
    upcoming(cron, timezone, from, 1)?.pop().ok_or(CronError::Syntax)
}

fn parse(cron: &str, timezone: &str) -> Result<Crontab, CronError> {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if fields.len() != 5 {
        return Err(CronError::Syntax);
    }

    cronexpr::parse_crontab(&format!("{} {timezone}", fields.join(" "))).map_err(|_| CronError::Syntax)
}

/// `cronexpr` still takes Jiff 0.2 timestamps, which cover the same range as Jiff 1.0's.
fn times(crontab: &Crontab, from: Timestamp) -> impl Iterator<Item = Result<Timestamp, CronError>> {
    let start = cronexpr::jiff::Timestamp::from_nanosecond(from.as_nanosecond()).map(MakeTimestamp);
    start
        .ok()
        .and_then(|start| crontab.iter_after(start).ok())
        .into_iter()
        .flatten()
        .map(|hour| {
            let hour = hour.map_err(|_| CronError::Syntax)?;

            Timestamp::from_nanosecond(hour.timestamp().as_nanosecond()).map_err(|_| CronError::Syntax)
        })
}

#[derive(Debug, thiserror::Error)]
pub enum FireError {
    #[error("Esta Routine já tem uma execução pendente ou em andamento.")]
    Open,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so `#[from]` can't derive this.
impl From<laravel::Error> for FireError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// The tick: every `Routine` that is not paused and whose hour came gets its `Firing`, and its next hour moves to the first
/// one after now. The row lock of the `Routine` makes two ticks at once create one `Firing`.
pub async fn fire_due() -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let due = Routine::query()
        .filter(Routine::paused_at.is_null() & Routine::next_at.le(now))
        .order_by(Routine::id)
        .get()
        .await?;

    for routine in due {
        if let Err(error) = Box::pin(fire_scheduled(routine.id)).await {
            tracing::error!(%error, routine_id = routine.id, "couldn't fire the Routine");
        }
    }

    Ok(())
}

async fn fire_scheduled(routine_id: i64) -> laravel::Result<()> {
    let device_id = db::transaction(async |tx| {
        let Some(mut routine) = Routine::query()
            .filter(Routine::id.eq(routine_id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(None);
        };
        let now = laravel::now().timestamp();
        if routine.is_paused() || routine.next_at > now {
            return Ok(None);
        }

        let workspace = Workspace::find_or_fail(routine.workspace_id).await?;
        let scheduled_at = routine.next_at;
        match next_after(&routine.cron, &workspace.timezone, now) {
            Ok(next_at) => update!(routine { next_at: next_at }).await?,
            // A stored cron that no longer parses would fire an error at every tick: it stops here until a person edits it.
            Err(error) => {
                update!(routine {
                    paused_at: now,
                    pause_reason: error.to_string(),
                })
                .await?;

                return Ok(None);
            }
        };

        fire(tx, &routine, scheduled_at, false).await
    })
    .await?;

    if let Some(device_id) = device_id {
        dispatch(device_id).await?;
    }

    Ok(())
}

/// "Run now": a manual `Firing` at this moment, which leaves the schedule as it is. It is refused while the `Routine` has a
/// `Firing` pending or running. A `Budget` exhausted or a `DeviceGrant` revoked still records the `Firing` as dropped.
pub async fn fire_now(routine: &Routine, _member: &Member) -> Result<RoutineFiring, FireError> {
    let fired = db::transaction(async |tx| {
        let routine = Routine::query()
            .filter(Routine::id.eq(routine.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if has_open_run(routine.id).await? {
            return Ok(Err(FireError::Open));
        }

        let now = laravel::now().timestamp();
        let device_id = fire(tx, &routine, now, true).await?;
        let firing = RoutineFiring::query()
            .filter(RoutineFiring::routine_id.eq(routine.id))
            .order_by(RoutineFiring::id.desc())
            .first_or_fail()
            .await?;

        Ok(Ok((firing, device_id)))
    })
    .await??;

    if let (_, Some(device_id)) = &fired {
        dispatch(*device_id).await?;
    }

    Ok(fired.0)
}

async fn has_open_run(routine_id: i64) -> laravel::Result<bool> {
    Run::query()
        .filter(Run::routine_id.eq(routine_id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
        .exists()
        .await
}

/// Records one `Firing` of `routine`, which the caller holds locked. Returns the `Device` to dispatch when it queued a `Run`.
/// The first rule that applies wins: another `Firing` open, a `DeviceGrant` revoked, a `Budget` exhausted. A paused `Agent`
/// or an `Offline` `Device` still queue the `Run`, which waits.
async fn fire(
    tx: &mut AnyTransaction<'_>,
    routine: &Routine,
    scheduled_at: Timestamp,
    manual: bool,
) -> laravel::Result<Option<i64>> {
    if has_open_run(routine.id).await? {
        let reason = "Outra execução desta Routine ainda estava pendente ou em andamento.";
        record(routine, scheduled_at, manual, FiringOutcome::Skipped, reason).await?;

        return Ok(None);
    }

    let mut root = lock(routine.channel_id).await?;
    let agent = Agent::query()
        .filter(Agent::id.eq(routine.agent_id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    let grant = DeviceGrant::find_or_fail(agent.device_grant_id).await?;
    if grant.revoked_at.is_some() {
        let text = format!(
            "@{} não rodou: o acesso do Device foi revogado (Routine {})",
            agent.name, routine.name
        );
        notice(&mut root, &text).await?;
        record(
            routine,
            scheduled_at,
            manual,
            FiringOutcome::Dropped,
            "O acesso do Device do Agent foi revogado.",
        )
        .await?;

        return Ok(None);
    }
    if budgets::blocks(tx, &agent, &mut root).await? {
        record(
            routine,
            scheduled_at,
            manual,
            FiringOutcome::Dropped,
            "O Budget do Agent ou do Device está esgotado.",
        )
        .await?;

        return Ok(None);
    }

    let sequence = root.last_sequence + 1;
    update!(root {
        last_sequence: sequence
    })
    .await?;
    let instruction = create!(Message {
        channel_id: root.id,
        routine_id: routine.id,
        sequence,
        body: routine.instruction.clone(),
    })
    .await?;
    let creator = Routine::query()
        .with(Routine::creator.with(Member::user))
        .filter(Routine::id.eq(routine.id))
        .first_or_fail()
        .await?;
    MessageCreated {
        workspace_id: root.workspace_id,
        payload: MessagePayload::new(
            &instruction,
            Author::routine(&creator),
            None,
            None,
            0,
            ConversationRef::of(&root).await?,
        ),
        recipient_user_ids: recipient_user_ids(root.id).await?,
    }
    .dispatch()
    .await?;

    let mut thread = lock(find_or_create(tx, &root, &instruction).await?.id).await?;
    let (run, device_id) = create_run(tx, &instruction, &agent, &mut thread, None, None, Some(routine.id)).await?;
    create!(RoutineFiring {
        routine_id: routine.id,
        run_id: run.id,
        scheduled_at: scheduled_at,
        manual: manual,
    })
    .await?;

    Ok(Some(device_id))
}

async fn record(
    routine: &Routine,
    scheduled_at: Timestamp,
    manual: bool,
    outcome: FiringOutcome,
    reason: &str,
) -> laravel::Result<()> {
    create!(RoutineFiring {
        routine_id: routine.id,
        scheduled_at: scheduled_at,
        manual: manual,
        outcome: outcome,
        reason: reason.to_owned(),
    })
    .await?;

    Ok(())
}

/// The opening of the input of a `Run` that a `Firing` started: the name of the `Routine`, the scheduled hour, whether a
/// person asked for it, and the hour and `Thread` of the last `Firing` that completed. `None` for any other `Run`.
/// `direct_member` is the person of a `DirectMessage`, and `root` the conversation that holds the `Thread`.
pub(crate) async fn run_header(
    run: &Run,
    root: &Channel,
    direct_member: Option<&str>,
) -> laravel::Result<Option<String>> {
    let Some(firing) = RoutineFiring::query()
        .filter(RoutineFiring::run_id.eq(run.id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let routine = Routine::find_or_fail(firing.routine_id).await?;
    let workspace = Workspace::find_or_fail(routine.workspace_id).await?;
    let timezone = workspace.timezone.as_str();

    let place = match direct_member {
        Some(member) => format!("the direct conversation with {member}"),
        None => format!("#{}", root.name),
    };
    let (routine_id, firing_id) = (routine.id, firing.id);
    let last = db::query!(
        "SELECT run_id FROM routine_firings
         JOIN runs ON runs.id = routine_firings.run_id
         WHERE routine_firings.routine_id = {routine_id} AND runs.status = 'completed' AND routine_firings.id <> {firing_id}
         ORDER BY routine_firings.scheduled_at DESC, routine_firings.id DESC LIMIT 1"
    )
    .scalar::<i64>()
    .await?;
    let last = match last {
        Some(run_id) => last_completed(run_id, &workspace, root).await?,
        None => "none yet".to_owned(),
    };

    Ok(Some(format!(
        "You are @{agent}, running the routine \"{name}\" in {place}.\n\
         A schedule started this run, so no person waits for the answer. Your final text is posted in a new thread as your reply.\n\n\
         ## Routine run\n\n\
         Routine: {name}\n\
         Scheduled for: {scheduled}\n\
         Manual run: {manual}\n\
         Last completed run: {last}\n\n",
        agent = run.agent_name,
        name = routine.name,
        scheduled = local(firing.scheduled_at, timezone)?,
        manual = if firing.manual { "yes" } else { "no" },
    )))
}

async fn last_completed(run_id: i64, workspace: &Workspace, root: &Channel) -> laravel::Result<String> {
    let firing = RoutineFiring::query()
        .filter(RoutineFiring::run_id.eq(run_id))
        .first_or_fail()
        .await?;
    let thread = Channel::find_or_fail(Run::find_or_fail(run_id).await?.channel_id).await?;
    let link = format!(
        "/workspaces/{}/channels/{}?thread={}",
        workspace.id,
        root.id,
        thread.parent_message_id.unwrap_or_default()
    );

    Ok(format!("{} · {link}", local(firing.scheduled_at, &workspace.timezone)?))
}

/// "2026-12-08 08:00 (America/Sao_Paulo)".
fn local(at: Timestamp, timezone: &str) -> laravel::Result<String> {
    Ok(format!("{} ({timezone})", at.in_tz(timezone)?.format("%Y-%m-%d %H:%M")))
}
