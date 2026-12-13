use laravel::db::{self, AnyTransaction};
use laravel::model::update;
use laravel::time::Timestamp;
use regents_protocol::run::Tokens;
use serde_json::{Value, json};

use crate::actions::audit_events::{self, Subject};
use crate::actions::{budget_alerts, messages, runs};
use crate::models::{
    self, Agent, AuditAction, AuditSubject, BudgetScope, BudgetUsage, BudgetWindow, Channel, Device, DeviceGrant,
    Exhaustion, FiringOutcome, Locale, Notice, Routine, RoutineFiring, Run, RunStatus, User, Workspace, window_end,
    window_start, window_word,
};

/// Sets the ceiling of the `Agent`; no ceiling clears it. Only a change writes an `AuditEvent`.
pub async fn set_agent(
    actor: &User,
    agent: &Agent,
    ceiling: (Option<i64>, Option<BudgetWindow>),
) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut current = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let before = ceiling_fields(current.budget_tokens, current.budget_window);
        update!(current {
            budget_tokens: ceiling.0,
            budget_window: ceiling.1,
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::AgentBudget,
                current.id,
                &current.name,
            ),
            AuditAction::Updated,
            before,
            ceiling_fields(current.budget_tokens, current.budget_window),
        )
        .await
    })
    .await
}

/// Sets the ceiling of the `DeviceGrant`; no ceiling clears it. Only a change writes an `AuditEvent`.
pub async fn set_grant(
    actor: &User,
    grant: &DeviceGrant,
    ceiling: (Option<i64>, Option<BudgetWindow>),
) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut current = DeviceGrant::query()
            .filter(DeviceGrant::id.eq(grant.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let device = Device::find_or_fail(current.device_id).await?;
        let before = ceiling_fields(current.budget_tokens, current.budget_window);
        update!(current {
            budget_tokens: ceiling.0,
            budget_window: ceiling.1,
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::DeviceGrantBudget,
                current.id,
                &device.name,
            ),
            AuditAction::Updated,
            before,
            ceiling_fields(current.budget_tokens, current.budget_window),
        )
        .await
    })
    .await
}

fn ceiling_fields(tokens: Option<i64>, window: Option<BudgetWindow>) -> Value {
    json!({ "budget_tokens": tokens, "budget_window": window })
}

/// The usage total of the `Run` arrived: saves it and, when it takes the `Budget` of the `Agent` or of its
/// `DeviceGrant` to the ceiling, asks the daemon to stop the `Run` with the cause `budget`. The total replaces the
/// last one, so a repeated event leaves the same state.
pub async fn record_usage(run_id: i64, tokens: &Tokens) -> laravel::Result<()> {
    let saved = db::transaction(async |_| {
        let mut run = Run::query()
            .filter(Run::id.eq(run_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if run.status != RunStatus::Running {
            return Ok(None);
        }
        update!(run {
            input_tokens: count(tokens.input),
            cache_write_tokens: count(tokens.cache_write),
            cache_read_tokens: count(tokens.cache_read),
            output_tokens: count(tokens.output),
        })
        .await?;

        Ok(Some(run))
    })
    .await?;

    // Boxed: the cut is rare, and its future would grow every caller of `record_usage` until a debug build overflows the stack.
    if let Some(run) = saved.filter(|run| !run.stopping) {
        Box::pin(cut_if_exhausted(run)).await?;
    }

    Ok(())
}

/// A `Run` counts in the window it started in, so one that runs past midnight is still cut by the `Budget` of the day before.
async fn cut_if_exhausted(run: Run) -> laravel::Result<()> {
    let started_at = run.started_at.unwrap_or(run.triggered_at);
    let agent = Agent::find_or_fail(run.agent_id).await?;
    let grant_id = run.grant_id(&agent);
    if let Some(exhaustion) = exhaustion_on(&agent, grant_id, started_at).await? {
        budget_alerts::announce_exhausted(run.agent_id, &exhaustion).await?;
        runs::stop_for_budget(&run, &exhaustion).await?;
        for agent_id in covered_agents(&run, &exhaustion).await? {
            stop_running_of_the_window(agent_id, run.id).await?;
            stop_queued(agent_id, &exhaustion, None).await?;
        }
    }

    Ok(())
}

/// The `Agent` of the `Run`, or every `Agent` of its `DeviceGrant` when the grant `Budget` is the one exhausted.
async fn covered_agents(run: &Run, exhaustion: &Exhaustion) -> laravel::Result<Vec<i64>> {
    if exhaustion.scope == BudgetScope::Agent {
        return Ok(vec![run.agent_id]);
    }
    let grant_id = Agent::find_or_fail(run.agent_id).await?.device_grant_id;

    Ok(Agent::query()
        .filter(Agent::device_grant_id.eq(grant_id))
        .get()
        .await?
        .into_iter()
        .map(|agent| agent.id)
        .collect())
}

/// The other `Running` `Run`s of `agent_id` stop when their own window is exhausted: one that started in an earlier window
/// is not covered by this cut and goes on.
async fn stop_running_of_the_window(agent_id: i64, except: i64) -> laravel::Result<()> {
    let running = Run::query()
        .filter(
            Run::agent_id.eq(agent_id)
                & Run::status.eq(RunStatus::Running)
                & Run::stopping.eq(false)
                & Run::id.ne(except),
        )
        .order_by(Run::id)
        .get()
        .await?;
    for candidate in running {
        let started_at = candidate.started_at.unwrap_or(candidate.triggered_at);
        if let Some(own) = exhaustion(agent_id, started_at).await? {
            runs::stop_for_budget(&candidate, &own).await?;
        }
    }

    Ok(())
}

/// The notice, when the `Budget` of `agent` is exhausted: the trigger creates no `Run`, and `channel`, which the caller holds
/// locked, gets the notice. The `Queued` `Run`s of the `Agent` stop after the commit.
// Each step is boxed: this check runs inside every trigger, and a debug build overflows the stack of a test thread when
// its future is big.
pub(crate) async fn blocks(
    tx: &mut AnyTransaction<'_>,
    agent: &Agent,
    channel: &mut Channel,
) -> laravel::Result<Option<Notice>> {
    let Some((exhaustion, notice)) = Box::pin(exhausted_notice(agent)).await? else {
        return Ok(None);
    };
    messages::notice(channel, &notice).await?;
    Box::pin(stop_queued_after_commit(tx, agent.id, exhaustion, channel.id)).await?;

    Ok(Some(notice))
}

/// [`blocks`] for a `Firing` of `routine`. Only the first `Firing` the `Budget` drops in its window leaves a notice, which
/// names the `Routine`; the next ones are only in its history. Returns the notice without the name.
pub(crate) async fn blocks_firing(
    tx: &mut AnyTransaction<'_>,
    agent: &Agent,
    channel: &mut Channel,
    routine: &Routine,
) -> laravel::Result<Option<Notice>> {
    let Some((exhaustion, notice)) = Box::pin(exhausted_notice(agent)).await? else {
        return Ok(None);
    };
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let since = window_start(exhaustion.window, laravel::now().timestamp(), &workspace.timezone)?;
    let told = RoutineFiring::query()
        .filter(
            RoutineFiring::routine_id.eq(routine.id)
                & RoutineFiring::outcome.eq(FiringOutcome::Dropped)
                & RoutineFiring::created_at.ge(since),
        )
        .exists()
        .await?;
    if !told
        && let Notice::BudgetExhausted {
            agent,
            exhaustion: counted,
            ..
        } = notice.clone()
    {
        let named = Notice::BudgetExhausted {
            agent,
            exhaustion: counted,
            routine: Some(routine.name.clone()),
        };
        messages::notice(channel, &named).await?;
    }
    Box::pin(stop_queued_after_commit(tx, agent.id, exhaustion, channel.id)).await?;

    Ok(Some(notice))
}

async fn exhausted_notice(agent: &Agent) -> laravel::Result<Option<(Exhaustion, Notice)>> {
    let Some(exhaustion) = exhaustion(agent.id, laravel::now().timestamp()).await? else {
        return Ok(None);
    };
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let notice = notice_of(&agent.name, &exhaustion, &workspace.timezone);
    budget_alerts::announce_exhausted(agent.id, &exhaustion).await?;

    Ok(Some((exhaustion, notice)))
}

async fn stop_queued_after_commit(
    tx: &mut AnyTransaction<'_>,
    agent_id: i64,
    exhaustion: Exhaustion,
    channel_id: i64,
) -> laravel::Result<()> {
    tx.after_commit(move || async move {
        if let Err(error) = stop_queued(agent_id, &exhaustion, Some(channel_id)).await {
            tracing::error!(%error, agent_id, "couldn't stop the queued Runs of the exhausted Agent");
        }

        Ok(())
    })
    .await
}

/// Before the `Device` starts its `Queued` `Run`s: those of an `Agent` whose `Budget` ran out after they queued (a ceiling
/// lowered, a `Run` that reported its usage only at the end, another `Agent` on the same `DeviceGrant`) stop with a notice.
pub(crate) async fn stop_queued_of_exhausted(device_id: i64) -> laravel::Result<()> {
    let owned: Vec<i64> = Agent::query()
        .has_where(Agent::device_grant, DeviceGrant::device_id.eq(device_id))
        .get()
        .await?
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    let mut waiting: Vec<i64> = Run::query()
        .filter(Run::status.eq(RunStatus::Queued) & Run::agent_id.is_in(&owned))
        .get()
        .await?
        .into_iter()
        .map(|run| run.agent_id)
        .collect();
    waiting.sort_unstable();
    waiting.dedup();

    let now = laravel::now().timestamp();
    for agent_id in waiting {
        if let Some(exhaustion) = exhaustion(agent_id, now).await? {
            budget_alerts::announce_exhausted(agent_id, &exhaustion).await?;
            stop_queued(agent_id, &exhaustion, None).await?;
        }
    }

    Ok(())
}

/// The `Budget` of the `Agent`, or of its `DeviceGrant`, whose consumption in the window that holds `at` is at the ceiling
/// or over it. The `Agent` goes first.
pub async fn exhaustion(agent_id: i64, at: Timestamp) -> laravel::Result<Option<Exhaustion>> {
    let agent = Agent::find_or_fail(agent_id).await?;

    exhaustion_on(&agent, agent.device_grant_id, at).await
}

/// [`exhaustion`] with the `Budget` of the `DeviceGrant` `grant_id` in place of the binding of the `Agent`: a `Run` that
/// started counts on the grant it started on. An unbound `Agent` has only its own `Budget`.
async fn exhaustion_on(agent: &Agent, grant_id: Option<i64>, at: Timestamp) -> laravel::Result<Option<Exhaustion>> {
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let grant = match grant_id {
        Some(id) => DeviceGrant::find(id).await?,
        None => None,
    };

    let mut scopes = vec![(BudgetScope::Agent, agent.id, agent.budget_tokens, agent.budget_window)];
    if let Some(grant) = &grant {
        scopes.push((
            BudgetScope::DeviceGrant,
            grant.id,
            grant.budget_tokens,
            grant.budget_window,
        ));
    }
    for (scope, id, limit, window) in scopes {
        let Some(usage) = usage(scope, id, limit, window, &workspace.timezone, at).await? else {
            continue;
        };
        if usage.used >= usage.limit {
            return Ok(Some(Exhaustion {
                scope,
                window: usage.window,
                used: usage.used,
                limit: usage.limit,
                resets_at: usage.resets_at,
                timezone: workspace.timezone.clone(),
            }));
        }
    }

    Ok(None)
}

/// The consumption of the `Agent` in the current window, or `None` when it has no `Budget`.
pub async fn of_agent(agent: &Agent, timezone: &str) -> laravel::Result<Option<BudgetUsage>> {
    usage(
        BudgetScope::Agent,
        agent.id,
        agent.budget_tokens,
        agent.budget_window,
        timezone,
        laravel::now().timestamp(),
    )
    .await
}

/// The consumption of every `Agent` on the `DeviceGrant` in the current window, or `None` when it has no `Budget`.
pub async fn of_grant(grant: &DeviceGrant, timezone: &str) -> laravel::Result<Option<BudgetUsage>> {
    usage(
        BudgetScope::DeviceGrant,
        grant.id,
        grant.budget_tokens,
        grant.budget_window,
        timezone,
        laravel::now().timestamp(),
    )
    .await
}

async fn usage(
    scope: BudgetScope,
    id: i64,
    limit: Option<i64>,
    window: Option<BudgetWindow>,
    timezone: &str,
    at: Timestamp,
) -> laravel::Result<Option<BudgetUsage>> {
    let (Some(limit), Some(window)) = (limit, window) else {
        return Ok(None);
    };
    let since = window_start(window, at, timezone)?;
    let resets_at = window_end(window, at, timezone)?;
    let used = match scope {
        BudgetScope::Agent => used_by_agent(id, since, resets_at).await?,
        BudgetScope::DeviceGrant => used_by_grant(id, since, resets_at).await?,
    };

    Ok(Some(BudgetUsage {
        used,
        limit,
        window,
        resets_at,
        resets_when: resets_when(window, resets_at, timezone)?,
    }))
}

/// Every `Queued` `Run` of the `Agent` ends `Stopped` with the cause `budget`, each with a notice in its conversation.
/// Nothing starts again when the window turns. The conversation of the trigger that found the `Budget` exhausted, `trigger`,
/// already has its notice.
async fn stop_queued(agent_id: i64, exhaustion: &Exhaustion, trigger: Option<i64>) -> laravel::Result<()> {
    let agent = Agent::find_or_fail(agent_id).await?;
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let queued = Run::query()
        .filter(Run::agent_id.eq(agent_id) & Run::status.eq(RunStatus::Queued))
        .order_by(Run::id)
        .get()
        .await?;
    let notice = notice_of(&agent.name, exhaustion, &workspace.timezone);

    for run in queued {
        // Stopping one `Run` dispatches again, which can reach here and stop the next one with its notice first.
        if Run::find_or_fail(run.id).await?.status != RunStatus::Queued {
            continue;
        }
        let stopped = runs::stop_for_budget(&run, exhaustion).await?;
        if stopped.status == RunStatus::Stopped && Some(stopped.channel_id) != trigger {
            db::transaction(async |_| {
                let mut channel = messages::lock(stopped.channel_id).await?;
                messages::notice(&mut channel, &notice).await
            })
            .await?;
        }
    }

    Ok(())
}

/// "@nora não rodou: Budget diário esgotado (12.400 / 12.000) · volta às 00:00" in Portuguese, in the timezone of the
/// `Workspace`. A weekly or monthly window also says the day. Each reader sees it in their own language.
fn notice_of(agent: &str, exhaustion: &Exhaustion, timezone: &str) -> Notice {
    Notice::BudgetExhausted {
        agent: agent.to_owned(),
        exhaustion: Exhaustion {
            timezone: timezone.to_owned(),
            ..exhaustion.clone()
        },
        routine: None,
    }
}

/// Why a `Firing` of the `Agent` would be dropped now: "Budget diário do Agent esgotado: os disparos são descartados até ele
/// voltar, às 00:00."
pub fn firing_dropped_reason(exhaustion: &Exhaustion, locale: Locale) -> String {
    let back = models::resets_when(exhaustion.window, exhaustion.resets_at, &exhaustion.timezone, locale);
    let (window, scope) = (window_word(exhaustion.window, locale), exhaustion.scope);

    match (locale, scope) {
        (Locale::PtBr, BudgetScope::Agent) => {
            format!("Budget {window} do Agent esgotado: os disparos são descartados até ele voltar, {back}.")
        }
        (Locale::PtBr, BudgetScope::DeviceGrant) => {
            format!("Budget {window} do Device esgotado: os disparos são descartados até ele voltar, {back}.")
        }
        (Locale::En, BudgetScope::Agent) => {
            format!("{window} Agent Budget exhausted: firings are dropped until it comes back, {back}.")
        }
        (Locale::En, BudgetScope::DeviceGrant) => {
            format!("{window} Device Budget exhausted: firings are dropped until it comes back, {back}.")
        }
    }
}

/// "às 00:00" for a daily window; a weekly or monthly one also says the day: "em 14/12 às 00:00".
pub(crate) fn resets_when(window: BudgetWindow, resets_at: Timestamp, timezone: &str) -> laravel::Result<String> {
    Ok(models::resets_when(window, resets_at, timezone, Locale::PtBr))
}

/// What a `Budget` counts: `cache_read` stays out, because it dominates the count and hides the real consumption. A `Run`
/// counts in the window it started in; one that never started has no tokens.
async fn used_by_agent(agent_id: i64, since: Timestamp, until: Timestamp) -> laravel::Result<i64> {
    let used = db::query!(
        "SELECT COALESCE(SUM(input_tokens + cache_write_tokens + output_tokens), 0)::bigint
         FROM runs WHERE agent_id = {agent_id}
           AND COALESCE(started_at, triggered_at) >= {since} AND COALESCE(started_at, triggered_at) < {until}"
    )
    .scalar::<i64>()
    .await?;

    Ok(used.unwrap_or(0))
}

async fn used_by_grant(grant_id: i64, since: Timestamp, until: Timestamp) -> laravel::Result<i64> {
    let used = db::query!(
        "SELECT COALESCE(SUM(r.input_tokens + r.cache_write_tokens + r.output_tokens), 0)::bigint
         FROM runs r JOIN agents a ON a.id = r.agent_id
         WHERE CASE WHEN r.started_at IS NULL THEN a.device_grant_id ELSE r.device_grant_id END = {grant_id}
           AND COALESCE(r.started_at, r.triggered_at) >= {since} AND COALESCE(r.started_at, r.triggered_at) < {until}"
    )
    .scalar::<i64>()
    .await?;

    Ok(used.unwrap_or(0))
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}
