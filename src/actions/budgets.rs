use laravel::db::{self, AnyTransaction};
use laravel::model::update;
use laravel::time::{Dates, Timestamp};
use regents_protocol::run::Tokens;

use crate::actions::{messages, runs};
use crate::models::{
    Agent, BudgetScope, BudgetUsage, BudgetWindow, Channel, DeviceGrant, Exhaustion, Run, RunStatus, Workspace,
    window_end, window_start,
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

async fn cut_if_exhausted(run: Run) -> laravel::Result<()> {
    if let Some(exhaustion) = exhaustion(run.agent_id).await? {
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
    let Some(exhaustion) = Box::pin(exhaustion(agent.id)).await? else {
        return Ok(None);
    };

    Box::pin(announce(tx, agent, channel, exhaustion)).await.map(Some)
}

async fn announce(
    tx: &mut AnyTransaction<'_>,
    agent: &Agent,
    channel: &mut Channel,
    exhaustion: Exhaustion,
) -> laravel::Result<String> {
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let text = notice_text(&agent.name, &exhaustion, &workspace.timezone)?;
    messages::notice(channel, &text).await?;

    let (agent_id, channel_id) = (agent.id, channel.id);
    tx.after_commit(move || async move {
        if let Err(error) = stop_queued(agent_id, &exhaustion, Some(channel_id)).await {
            tracing::error!(%error, agent_id, "couldn't stop the queued Runs of the exhausted Agent");
        }

        Ok(())
    })
    .await?;

    Ok(text)
}

/// The `Budget` of the `Agent`, or of its `DeviceGrant`, whose consumption of the current window is at the ceiling or
/// over it. The `Agent` goes first.
pub(crate) async fn exhaustion(agent_id: i64) -> laravel::Result<Option<Exhaustion>> {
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
        let Some(usage) = usage(scope, id, limit, window, &workspace.timezone).await? else {
            continue;
        };
        if usage.used >= usage.limit {
            return Ok(Some(Exhaustion {
                scope,
                window: usage.window,
                used: usage.used,
                limit: usage.limit,
                resets_at: usage.resets_at,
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
    )
    .await
}

async fn usage(
    scope: BudgetScope,
    id: i64,
    limit: Option<i64>,
    window: Option<BudgetWindow>,
    timezone: &str,
) -> laravel::Result<Option<BudgetUsage>> {
    let (Some(limit), Some(window)) = (limit, window) else {
        return Ok(None);
    };
    let now = laravel::now().timestamp();
    let since = window_start(window, now, timezone)?;
    let used = match scope {
        BudgetScope::Agent => used_by_agent(id, since).await?,
        BudgetScope::DeviceGrant => used_by_grant(id, since).await?,
    };
    let resets_at = window_end(window, now, timezone)?;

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

/// "às 00:00" for a daily window; a weekly or monthly one also says the day: "em 14/12 às 00:00".
fn resets_when(window: BudgetWindow, resets_at: Timestamp, timezone: &str) -> laravel::Result<String> {
    let resets = resets_at.in_tz(timezone)?;

    Ok(match window {
        BudgetWindow::Daily => format!("às {}", resets.format("%H:%M")),
        _ => format!("em {} às {}", resets.format("%d/%m"), resets.format("%H:%M")),
    })
}

/// The count with a dot between groups of 3 digits, like the front.
fn thousands(count: i64) -> String {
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

/// What a `Budget` counts: `cache_read` stays out, because it dominates the count and hides the real consumption.
async fn used_by_agent(agent_id: i64, since: Timestamp) -> laravel::Result<i64> {
    let used = db::query!(
        "SELECT COALESCE(SUM(input_tokens + cache_write_tokens + output_tokens), 0)::bigint
         FROM runs WHERE agent_id = {agent_id} AND triggered_at >= {since}"
    )
    .scalar::<i64>()
    .await?;

    Ok(used.unwrap_or(0))
}

async fn used_by_grant(grant_id: i64, since: Timestamp) -> laravel::Result<i64> {
    let used = db::query!(
        "SELECT COALESCE(SUM(r.input_tokens + r.cache_write_tokens + r.output_tokens), 0)::bigint
         FROM runs r JOIN agents a ON a.id = r.agent_id
         WHERE a.device_grant_id = {grant_id} AND r.triggered_at >= {since}"
    )
    .scalar::<i64>()
    .await?;

    Ok(used.unwrap_or(0))
}

fn count(tokens: u64) -> i64 {
    i64::try_from(tokens).unwrap_or(i64::MAX)
}
