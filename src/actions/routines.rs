use cronexpr::{Crontab, MakeTimestamp};
use laravel::db::{self, AnyTransaction, Json};
use laravel::model::{Relation as _, create, update};
use laravel::time::{Dates, Timestamp, ToSpan};
use serde_json::{Value, json};

use crate::actions::audit_events::{self, Actor, Subject};
use crate::actions::budgets;
use crate::actions::mentions;
use crate::actions::messages::{lock, notice, recipient_user_ids};
use crate::actions::run_origin;
use crate::actions::runs::{Origin, create_run, dispatch, stop};
use crate::actions::threads::find_or_create;
use crate::events::MessageCreated;
use crate::models::{
    Agent, AuditAction, AuditSubject, Author, Channel, ConversationRef, DeviceGrant, FiringOutcome, Locale, Member,
    Message, MessagePayload, Notice, Routine, RoutineFiring, Run, RunStatus, User, Workspace,
};

/// The shortest gap between two hours of one cron, and how far ahead the check looks.
const MIN_INTERVAL_MINUTES: i64 = 15;
const CHECKED_HOURS: i64 = 48;
/// A tick runs every 15 seconds: an hour found later than this was lost while the server was down, and never fires.
const LATE_MINUTES: i64 = 5;

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum CronError {
    #[error("A agenda precisa de 5 campos de cron válidos (minuto hora dia mês dia-da-semana).")]
    Syntax,
    #[error("O intervalo mínimo entre duas execuções é 15 minutos.")]
    TooFrequent,
    /// Valid fields that never meet, like the 31st of February.
    #[error("Esta agenda nunca dispara.")]
    Never,
}

/// `Ok` when `cron` has 5 valid fields and no two hours of the 48 hours from its first hour after `from`, in `timezone`,
/// are closer than 15 minutes. Every day the cron fires repeats the same hours, so its first 48 hours show the shortest gap.
pub fn validate_cron(cron: &str, timezone: &str, from: Timestamp) -> Result<(), CronError> {
    let crontab = parse(cron, timezone)?;
    let mut hours = times(&crontab, from);
    let Some(mut previous) = hours.next().transpose()? else {
        return Err(CronError::Never);
    };
    let end = previous
        .checked_add(CHECKED_HOURS.hours())
        .map_err(|_| CronError::Syntax)?;
    for hour in hours.take_while(|hour| hour.as_ref().map_or(true, |hour| *hour <= end)) {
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
    upcoming(cron, timezone, from, 1)?.pop().ok_or(CronError::Never)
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
            let hour = hour.map_err(|_| CronError::Never)?;

            Timestamp::from_nanosecond(hour.timestamp().as_nanosecond()).map_err(|_| CronError::Syntax)
        })
}

/// The schedule in words for the five presets of the screen, and the cron itself for any other.
pub fn schedule_words(cron: &str) -> String {
    let fields: Vec<&str> = cron.split_whitespace().collect();
    if let ["*/15" | "*/20" | "*/30", "*", "*", "*", "*"] = fields[..] {
        return format!("A cada {} min", &fields[0][2..]);
    }
    let [minute, hour, "*", "*", weekday] = fields[..] else {
        return cron.to_owned();
    };
    if (minute, hour, weekday) == ("0", "*", "*") {
        return "A cada hora".to_owned();
    }
    let (Ok(hour), Ok(minute)) = (hour.parse::<u8>(), minute.parse::<u8>()) else {
        return cron.to_owned();
    };
    if hour > 23 || minute > 59 {
        return cron.to_owned();
    }
    let prefix = match weekday {
        "*" => "Todo dia",
        "1-5" => "Dias úteis",
        "1" => "Toda segunda",
        _ => return cron.to_owned(),
    };

    format!("{prefix} às {hour:02}:{minute:02}")
}

/// What a person writes in the form of a `Routine`.
pub struct Draft<'a> {
    pub name: &'a str,
    pub instruction: &'a str,
    pub agent_id: i64,
    pub channel_id: i64,
    pub cron: &'a str,
}

#[derive(Debug, thiserror::Error)]
pub enum RoutineError {
    #[error("{0}")]
    Cron(#[from] CronError),
    #[error("{0}")]
    Orphan(String),
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so `#[from]` can't derive this.
impl From<laravel::Error> for RoutineError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// `cron` checked in the timezone of the `Workspace`, and its first hour after `now`.
fn first_hour(cron: &str, timezone: &str, now: Timestamp) -> Result<Timestamp, CronError> {
    validate_cron(cron, timezone, now)?;

    next_after(cron, timezone, now)
}

/// A `Routine` of `creator`, active, whose first `Firing` is the first hour of the cron after now.
pub async fn create_routine(
    actor: impl Into<Actor<'_>>,
    creator: &Member,
    draft: &Draft<'_>,
) -> Result<Routine, RoutineError> {
    let actor = actor.into();
    let workspace = Workspace::find_or_fail(creator.workspace_id).await?;
    let next_at = first_hour(draft.cron, &workspace.timezone, laravel::now().timestamp())?;

    Ok(db::transaction(async |_| {
        let routine = create!(Routine {
            workspace_id: creator.workspace_id,
            name: draft.name,
            instruction: draft.instruction,
            agent_id: draft.agent_id,
            channel_id: draft.channel_id,
            cron: draft.cron,
            creator_member_id: creator.id,
            next_at: next_at,
        })
        .await?;
        audit_events::created(actor, routine_subject(&routine), routine_fields(&routine).await?).await?;

        Ok(routine)
    })
    .await?)
}

/// Writes the form over the `Routine`. A new cron moves the next hour to its first one after now. Then a `Routine` that no
/// longer fits its creator, `Agent` or destination pauses.
pub async fn update_routine(
    actor: &User,
    editor: &Member,
    routine: &Routine,
    draft: &Draft<'_>,
) -> Result<Routine, RoutineError> {
    db::transaction(async |tx| {
        let mut routine = lock_routine(routine.id).await?;
        let next_at = if routine.cron == draft.cron {
            routine.next_at
        } else {
            let workspace = Workspace::find_or_fail(routine.workspace_id).await?;
            match first_hour(draft.cron, &workspace.timezone, laravel::now().timestamp()) {
                Ok(next_at) => next_at,
                Err(error) => return Ok(Err(error.into())),
            }
        };
        let before = routine_fields(&routine).await?;
        update!(routine {
            name: draft.name.to_owned(),
            instruction: draft.instruction.to_owned(),
            agent_id: draft.agent_id,
            channel_id: draft.channel_id,
            cron: draft.cron.to_owned(),
            next_at: next_at,
            editor_member_id: Some(editor.id),
        })
        .await?;
        audit_events::changed(
            actor,
            routine_subject(&routine),
            AuditAction::Updated,
            before,
            routine_fields(&routine).await?,
        )
        .await?;
        pause_orphans(tx, routine.workspace_id).await?;

        Ok(Ok(Routine::find_or_fail(routine.id).await?))
    })
    .await?
}

/// Pauses the `Routine` with `reason`. A `Routine` that is paused keeps its first pause.
pub async fn pause(actor: &User, routine: &Routine, reason: &str) -> laravel::Result<Routine> {
    db::transaction(async |_| {
        let mut routine = lock_routine(routine.id).await?;
        if !routine.is_paused() {
            let before = routine_fields(&routine).await?;
            update!(routine {
                paused_at: laravel::now().timestamp(),
                pause_reason: reason.to_owned(),
            })
            .await?;
            audit_events::changed(
                actor,
                routine_subject(&routine),
                AuditAction::Paused,
                before,
                routine_fields(&routine).await?,
            )
            .await?;
        }

        Routine::find_or_fail(routine.id).await
    })
    .await
}

/// Resumes the `Routine` at the first hour of its cron after now: the hours lost while it was paused never fire. A `Routine`
/// that still cannot run stays paused, with the reason.
pub async fn resume(actor: &User, routine: &Routine) -> Result<Routine, RoutineError> {
    db::transaction(async |tx| {
        let mut routine = lock_routine(routine.id).await?;
        if routine.is_paused() {
            let workspace = Workspace::find_or_fail(routine.workspace_id).await?;
            let next_at = match next_after(&routine.cron, &workspace.timezone, laravel::now().timestamp()) {
                Ok(next_at) => next_at,
                Err(error) => return Ok(Err(error.into())),
            };
            let before = routine_fields(&routine).await?;
            update!(routine {
                paused_at: None::<Timestamp>,
                pause_reason: None::<String>,
                next_at: next_at,
            })
            .await?;
            let orphan = pause_if_orphan(tx, &routine).await?;
            let resumed = Routine::find_or_fail(routine.id).await?;
            audit_events::changed(
                actor,
                routine_subject(&resumed),
                AuditAction::Resumed,
                before,
                routine_fields(&resumed).await?,
            )
            .await?;
            if let Some(reason) = orphan {
                return Ok(Err(RoutineError::Orphan(reason)));
            }
        }

        Ok(Ok(Routine::find_or_fail(routine.id).await?))
    })
    .await?
}

/// Deletes the `Routine` with its `Firing`s and stops the `Run` it has open. The other `Run`s stay, outside the `Routine`:
/// their tokens count in the `Budget`. The instruction of the root `Message` stays, with no author.
pub async fn destroy_routine(actor: &User, routine: &Routine) -> laravel::Result<()> {
    let open = db::transaction(async |_| {
        let Some(routine) = Routine::query()
            .filter(Routine::id.eq(routine.id))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Vec::new());
        };
        let open = Run::query()
            .filter(Run::routine_id.eq(routine.id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
            .get()
            .await?;
        audit_events::removed(actor, routine_subject(&routine), routine_fields(&routine).await?).await?;
        Routine::query().filter(Routine::id.eq(routine.id)).delete().await?;

        Ok(open)
    })
    .await?;
    for run in open {
        stop(&run).await?;
    }

    Ok(())
}

fn routine_subject(routine: &Routine) -> Subject {
    Subject::new(
        Some(routine.workspace_id),
        AuditSubject::Routine,
        routine.id,
        &routine.name,
    )
}

/// The fields of a `Routine` that an `AuditEvent` records. The agent and the channel are written by name, so the row
/// still reads after either is renamed or archived. `channel_id` says who may read the instruction: see `audit_trail`.
async fn routine_fields(routine: &Routine) -> laravel::Result<Value> {
    let agent = Agent::find_or_fail(routine.agent_id).await?;
    let channel = Channel::find_or_fail(routine.channel_id).await?;

    Ok(json!({
        "name": routine.name,
        "instruction": routine.instruction,
        "agent": agent.name,
        "channel": channel.name,
        "channel_id": channel.id,
        "cron": routine.cron,
        "paused": routine.is_paused(),
        "pause_reason": routine.pause_reason,
    }))
}

async fn lock_routine(id: i64) -> laravel::Result<Routine> {
    Routine::query()
        .filter(Routine::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}

/// Pauses, with the reason, the active `Routine`s of the `Workspace` that cannot run any more: their `Agent` left the
/// `Channel`, or their creator left the `Workspace` or lost sight of the destination. Call it in the transaction that
/// takes the `Agent` or the `Member` out, after the removal. The rows lock in the order the `Routine` comes first.
pub async fn pause_orphans(tx: &mut AnyTransaction<'_>, workspace_id: i64) -> laravel::Result<()> {
    pause_orphans_among(tx, workspace_id, None).await
}

/// The reason, when `routine`, active and locked by the caller, cannot run any more: it is then paused with it.
async fn pause_if_orphan(tx: &mut AnyTransaction<'_>, routine: &Routine) -> laravel::Result<Option<String>> {
    pause_orphans_among(tx, routine.workspace_id, Some(routine.id)).await?;

    let routine = Routine::find_or_fail(routine.id).await?;

    Ok(routine.paused_at.and(routine.pause_reason))
}

async fn pause_orphans_among(tx: &mut AnyTransaction<'_>, workspace_id: i64, only: Option<i64>) -> laravel::Result<()> {
    let now = laravel::now();
    let only = only.unwrap_or(0);
    db::query!(
        tx,
        "WITH state AS (
             SELECT routines.id,
                    members.removed_at IS NOT NULL AS removed,
                    NOT EXISTS (SELECT 1 FROM agent_channel_participants
                                WHERE channel_id = routines.channel_id AND agent_id = routines.agent_id) AS agent_out,
                    NOT ((channels.kind = 'channel' AND channels.visibility = 'public')
                         OR EXISTS (SELECT 1 FROM channel_participants
                                    WHERE channel_id = routines.channel_id AND member_id = routines.creator_member_id)) AS blind
             FROM routines
             JOIN channels ON channels.id = routines.channel_id
             JOIN members ON members.id = routines.creator_member_id
             WHERE routines.workspace_id = {workspace_id} AND routines.paused_at IS NULL
               AND ({only} = 0 OR routines.id = {only}))
         UPDATE routines
         SET paused_at = {now}, updated_at = {now},
             pause_reason = CASE WHEN state.removed THEN 'O criador deixou o Workspace.'
                                 WHEN state.agent_out THEN 'O Agent saiu do canal.'
                                 ELSE 'O criador perdeu o acesso ao destino.' END
         FROM state
         WHERE routines.id = state.id AND (state.removed OR state.agent_out OR state.blind)"
    )
    .update()
    .await?;

    Ok(())
}

#[derive(Debug, thiserror::Error)]
pub enum FireError {
    #[error("Retome a Routine antes de executá-la agora.")]
    Paused,
    #[error("Esta Routine já tem uma execução pendente ou em andamento.")]
    Open,
    #[error("{0}")]
    Orphan(String),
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
/// one after now. An hour more than 5 minutes late moves on with no `Firing`. The row lock of the `Routine` makes two ticks at once create one `Firing`.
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
        if routine.is_paused() || routine.next_at > now || pause_if_orphan(tx, &routine).await?.is_some() {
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

        if now.duration_since(scheduled_at).as_secs() > LATE_MINUTES * 60 {
            return Ok(None);
        }

        fire(tx, &routine, scheduled_at, false).await
    })
    .await?;

    if let Some(device_id) = device_id {
        dispatch(device_id).await?;
    }

    Ok(())
}

/// "Run now": a manual `Firing` at this moment, which leaves the schedule as it is. It is refused while the `Routine` has a
/// `Firing` pending or running, or paused. A `Budget` exhausted or a `DeviceGrant` revoked still records the `Firing` as dropped.
pub async fn fire_now(routine: &Routine) -> Result<RoutineFiring, FireError> {
    let fired = db::transaction(async |tx| {
        let routine = Routine::query()
            .filter(Routine::id.eq(routine.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if routine.is_paused() {
            return Ok(Err(FireError::Paused));
        }
        if has_open_run(routine.id).await? {
            return Ok(Err(FireError::Open));
        }
        if let Some(reason) = pause_if_orphan(tx, &routine).await? {
            return Ok(Err(FireError::Orphan(reason)));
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

pub async fn has_open_run(routine_id: i64) -> laravel::Result<bool> {
    Run::query()
        .filter(Run::routine_id.eq(routine_id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
        .exists()
        .await
}

/// Records one `Firing` of `routine`, which the caller holds locked. Returns the `Device` to dispatch when it queued a `Run`.
/// The first rule that applies wins: another `Firing` open, an `Agent` archived, a `DeviceGrant` revoked, a `Budget`
/// exhausted. A paused `Agent` or an `Offline` `Device` still queue the `Run`, which waits.
async fn fire(
    tx: &mut AnyTransaction<'_>,
    routine: &Routine,
    scheduled_at: Timestamp,
    manual: bool,
) -> laravel::Result<Option<i64>> {
    if has_open_run(routine.id).await? {
        let reason = "Outra execução desta Routine ainda estava pendente ou em andamento.";
        record(routine, scheduled_at, manual, FiringOutcome::Skipped, reason, None).await?;

        return Ok(None);
    }

    let mut root = lock(routine.channel_id).await?;
    let agent = Agent::query()
        .filter(Agent::id.eq(routine.agent_id))
        .lock_for_update()
        .first_or_fail()
        .await?;
    if agent.is_archived() {
        record(
            routine,
            scheduled_at,
            manual,
            FiringOutcome::Dropped,
            "O Agent está arquivado.",
            None,
        )
        .await?;

        return Ok(None);
    }
    if agent.is_maestro && !agent.is_bound() {
        notice(&mut root, &Notice::MaestroUnbound).await?;
        record(
            routine,
            scheduled_at,
            manual,
            FiringOutcome::Dropped,
            "O maestro não está ligado a um Device.",
            None,
        )
        .await?;

        return Ok(None);
    }
    let grant = match agent.device_grant_id {
        Some(grant_id) => Some(DeviceGrant::find_or_fail(grant_id).await?),
        None => None,
    };
    if grant.is_none_or(|grant| grant.revoked_at.is_some()) {
        let revoked = Notice::FiringRevoked {
            agent: agent.name.clone(),
            routine: routine.name.clone(),
        };
        notice(&mut root, &revoked).await?;
        record(
            routine,
            scheduled_at,
            manual,
            FiringOutcome::Dropped,
            "O acesso do Device do Agent foi revogado.",
            None,
        )
        .await?;

        return Ok(None);
    }
    if let Some(notice) = budgets::blocks_firing(tx, &agent, &mut root, routine).await? {
        let why = notice.reason(Locale::PtBr);
        record(
            routine,
            scheduled_at,
            manual,
            FiringOutcome::Dropped,
            &why,
            Some(&notice),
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
        routine_name: routine.name.clone(),
        sequence,
        body: routine.instruction.clone(),
    })
    .await?;
    mentions::record(instruction.id, &routine.instruction).await?;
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
    let (run, device_id) = create_run(
        tx,
        &instruction,
        &agent,
        &mut thread,
        Origin {
            routine_id: Some(routine.id),
            origin_member_id: run_origin::origin_at_queue(&instruction, None, None, Some(routine), None).await?,
            ..Origin::default()
        },
    )
    .await?;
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
    notice: Option<&Notice>,
) -> laravel::Result<()> {
    create!(RoutineFiring {
        routine_id: routine.id,
        scheduled_at: scheduled_at,
        manual: manual,
        outcome: outcome,
        reason: reason.to_owned(),
        notice: notice.cloned().map(Json),
    })
    .await?;

    Ok(())
}

/// The opening of the input of a `Run` that a `Firing` started: the name of the `Routine`, the scheduled hour, whether a
/// person asked for it, and the hour and `Thread` of the last `Firing` that completed. `None` for any other `Run`.
/// It comes in two parts: who the `Agent` is and where, then the data of this execution.
/// `direct_member` is the person of a `DirectMessage`, and `root` the conversation that holds the `Thread`.
pub(crate) async fn run_header(
    run: &Run,
    root: &Channel,
    direct_member: Option<&str>,
) -> laravel::Result<Option<(String, String)>> {
    let Some(firing) = firing_of(run).await? else {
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

    let identity = format!(
        "You are @{agent}, running the routine \"{name}\" in {place}.\n\
         A schedule started this run, so no person waits for the answer. Your final text is posted in a new thread as your reply.\n\n",
        agent = run.agent_name,
        name = routine.name,
    );
    let execution = format!(
        "## Routine run\n\n\
         Routine: {name}\n\
         Scheduled for: {scheduled}\n\
         Manual run: {manual}\n\
         Last completed run: {last}\n\n",
        name = routine.name,
        scheduled = local(firing.scheduled_at, timezone)?,
        manual = if firing.manual { "yes" } else { "no" },
    );

    Ok(Some((identity, execution)))
}

/// The `Firing` that opened `run`, or the one that opened the `Run` it retries, so a retry keeps the header of its `Routine`.
async fn firing_of(run: &Run) -> laravel::Result<Option<RoutineFiring>> {
    let (mut run_id, mut retry_of) = (run.id, run.retry_of_id);
    loop {
        if let Some(firing) = RoutineFiring::query()
            .filter(RoutineFiring::run_id.eq(run_id))
            .first()
            .await?
        {
            return Ok(Some(firing));
        }
        let Some(previous) = retry_of else {
            return Ok(None);
        };
        let previous = Run::find_or_fail(previous).await?;
        (run_id, retry_of) = (previous.id, previous.retry_of_id);
    }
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
