use laravel::db::{self, AnyTransaction};
use laravel::model::update;
use laravel::time::{Dates, Timestamp};
use regents_protocol::run::Tokens;

use crate::actions::{budget_alerts, messages, runs};
use crate::models::{
    Agent, BudgetScope, BudgetUsage, BudgetWindow, Channel, DeviceGrant, Exhaustion, FiringOutcome, Routine,
    RoutineFiring, Run, RunStatus, Workspace, window_end, window_start,
};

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
    if let Some(exhaustion) = exhaustion(run.agent_id, started_at).await? {
        budget_alerts::announce_exhausted(run.agent_id, &exhaustion).await?;
        runs::stop_for_budget(&run, &exhaustion).await?;
        stop_queued(run.agent_id, &exhaustion, None).await?;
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
) -> laravel::Result<Option<String>> {
    let Some((exhaustion, text)) = Box::pin(exhausted_notice(agent)).await? else {
        return Ok(None);
    };
    messages::notice(channel, &text).await?;
    Box::pin(stop_queued_after_commit(tx, agent.id, exhaustion, channel.id)).await?;

    Ok(Some(text))
}

/// [`blocks`] for a `Firing` of `routine`. Only the first `Firing` the `Budget` drops in its window leaves a notice, which
/// names the `Routine`; the next ones are only in its history. Returns the notice without the name.
pub(crate) async fn blocks_firing(
    tx: &mut AnyTransaction<'_>,
    agent: &Agent,
    channel: &mut Channel,
    routine: &Routine,
) -> laravel::Result<Option<String>> {
    let Some((exhaustion, text)) = Box::pin(exhausted_notice(agent)).await? else {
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
    if !told {
        messages::notice(channel, &format!("{text} (Routine {})", routine.name)).await?;
    }
    Box::pin(stop_queued_after_commit(tx, agent.id, exhaustion, channel.id)).await?;

    Ok(Some(text))
}

async fn exhausted_notice(agent: &Agent) -> laravel::Result<Option<(Exhaustion, String)>> {
    let Some(exhaustion) = exhaustion(agent.id, laravel::now().timestamp()).await? else {
        return Ok(None);
    };
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let text = notice_text(&agent.name, &exhaustion, &workspace.timezone)?;
    budget_alerts::announce_exhausted(agent.id, &exhaustion).await?;

    Ok(Some((exhaustion, text)))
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
    let agent = Agent::query()
        .with(Agent::device_grant)
        .filter(Agent::id.eq(agent_id))
        .first_or_fail()
        .await?;
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let grant = &agent.device_grant;

    for (scope, id, limit, window) in [
        (BudgetScope::Agent, agent.id, agent.budget_tokens, agent.budget_window),
        (
            BudgetScope::DeviceGrant,
            grant.id,
            grant.budget_tokens,
            grant.budget_window,
        ),
    ] {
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
    let text = notice_text(&agent.name, exhaustion, &workspace.timezone)?;

    for run in queued {
        // Stopping one `Run` dispatches again, which can reach here and stop the next one with its notice first.
        if Run::find_or_fail(run.id).await?.status != RunStatus::Queued {
            continue;
        }
        let stopped = runs::stop_for_budget(&run, exhaustion).await?;
        if stopped.status == RunStatus::Stopped && Some(stopped.channel_id) != trigger {
            db::transaction(async |_| {
                let mut channel = messages::lock(stopped.channel_id).await?;
                messages::notice(&mut channel, &text).await
            })
            .await?;
        }
    }

    Ok(())
}

/// "@nora não rodou: Budget diário esgotado (12.400 / 12.000) · volta às 00:00", in the timezone of the `Workspace`.
/// A weekly or monthly window also says the day.
fn notice_text(agent: &str, exhaustion: &Exhaustion, timezone: &str) -> laravel::Result<String> {
    let window = match exhaustion.window {
        BudgetWindow::Daily => "diário",
        BudgetWindow::Weekly => "semanal",
        BudgetWindow::Monthly => "mensal",
    };
    let scope = match exhaustion.scope {
        BudgetScope::Agent => "",
        BudgetScope::DeviceGrant => " do Device",
    };
    let back = resets_when(exhaustion.window, exhaustion.resets_at, timezone)?;

    Ok(format!(
        "@{agent} não rodou: Budget {window}{scope} esgotado ({} / {}) · volta {back}",
        thousands(exhaustion.used),
        thousands(exhaustion.limit)
    ))
}

/// Why a `Firing` of the `Agent` would be dropped now: "Budget diário esgotado: os disparos são descartados até ele voltar, às 00:00."
pub fn firing_dropped_reason(exhaustion: &Exhaustion) -> laravel::Result<String> {
    let window = match exhaustion.window {
        BudgetWindow::Daily => "diário",
        BudgetWindow::Weekly => "semanal",
        BudgetWindow::Monthly => "mensal",
    };
    let scope = match exhaustion.scope {
        BudgetScope::Agent => "do Agent",
        BudgetScope::DeviceGrant => "do Device",
    };
    let back = resets_when(exhaustion.window, exhaustion.resets_at, &exhaustion.timezone)?;

    Ok(format!(
        "Budget {window} {scope} esgotado: os disparos são descartados até ele voltar, {back}."
    ))
}

/// "às 00:00" for a daily window; a weekly or monthly one also says the day: "em 14/12 às 00:00".
pub(crate) fn resets_when(window: BudgetWindow, resets_at: Timestamp, timezone: &str) -> laravel::Result<String> {
    let resets = resets_at.in_tz(timezone)?;

    Ok(match window {
        BudgetWindow::Daily => format!("às {}", resets.format("%H:%M")),
        _ => format!("em {} às {}", resets.format("%d/%m"), resets.format("%H:%M")),
    })
}

/// The count with a dot between groups of 3 digits, like the front.
pub(crate) fn thousands(count: i64) -> String {
    let digits = count.max(0).to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            grouped.push('.');
        }
        grouped.push(digit);
    }

    grouped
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
         WHERE a.device_grant_id = {grant_id}
           AND COALESCE(r.started_at, r.triggered_at) >= {since} AND COALESCE(r.started_at, r.triggered_at) < {until}"
    )
    .scalar::<i64>()
    .await?;

    Ok(used.unwrap_or(0))
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}
