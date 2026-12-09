use laravel::db;
use laravel::model::update;
use laravel::time::Timestamp;
use regents_protocol::run::Tokens;

use crate::actions::runs;
use crate::models::{Agent, Run, RunCause, RunStatus, Workspace, window_start};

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

    match saved {
        Some(run) if !run.stopping && reached(run.agent_id).await? => {
            runs::stop_because(&run, RunCause::Budget).await?;
        }
        _ => {}
    }

    Ok(())
}

/// `true` when the consumption of the current window of the `Agent`, or of its `DeviceGrant`, is at the ceiling or over it.
async fn reached(agent_id: i64) -> laravel::Result<bool> {
    let agent = Agent::query()
        .with(Agent::device_grant)
        .filter(Agent::id.eq(agent_id))
        .first_or_fail()
        .await?;
    let workspace = Workspace::find_or_fail(agent.workspace_id).await?;
    let now = laravel::now().timestamp();

    if let (Some(limit), Some(window)) = (agent.budget_tokens, agent.budget_window) {
        let since = window_start(window, now, &workspace.timezone)?;
        if used_by_agent(agent.id, since).await? >= limit {
            return Ok(true);
        }
    }
    let grant = &agent.device_grant;
    if let (Some(limit), Some(window)) = (grant.budget_tokens, grant.budget_window) {
        let since = window_start(window, now, &workspace.timezone)?;
        if used_by_grant(grant.id, since).await? >= limit {
            return Ok(true);
        }
    }

    Ok(false)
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
