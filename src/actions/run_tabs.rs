use std::collections::HashMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::run_retries::last_retries;
use crate::actions::runs::trigger_kinds;
use crate::actions::search::readable;
use crate::features::Features;
use crate::models::{
    Agent, BudgetWindow, Channel, Device, LastRetry, Locale, Member, Run, RunStatus, RunTriggerKind, queue_label,
    window_end, window_start,
};
use crate::support::i18n::tr;

pub const PAGE: i64 = 50;
const MAX_PAGE: i64 = 10_000;
/// The letters of the request a row carries: the page cuts it at one line.
const ASKED: usize = 140;

#[derive(Serialize)]
pub struct RunsPage {
    pub runs: Vec<RunRow>,
    pub has_more: bool,
    /// The totals of the window, whatever the filter and the page; `null` with `FEATURE_RUN_TOTALS` off.
    pub totals: Option<RunTotals>,
}

impl RunsPage {
    /// The page as a reader of `locale` sees it: the errors that Regents wrote are in their language.
    pub fn localized(mut self, locale: Locale) -> Self {
        for run in &mut self.runs {
            run.error = run.error.take().map(|error| tr(locale, &error).into_owned());
        }

        self
    }
}

/// What the "Runs" tab sums over its window: every `Run` it lists, not only the ones of the page.
#[derive(Serialize)]
pub struct RunTotals {
    pub window: BudgetWindow,
    /// Only the statuses with a `Run` in the window, by status name.
    pub statuses: Vec<StatusCount>,
    /// Input, cache write and output of those `Run`s: what the `Budget` counts.
    pub tokens: i64,
}

#[derive(Serialize)]
pub struct StatusCount {
    pub status: RunStatus,
    pub count: i64,
}

/// A `Run` as the "Runs" tabs list it. `href` is the `Message` in its conversation, only for a reader of it.
#[derive(Serialize)]
pub struct RunRow {
    pub id: i64,
    pub agent_name: String,
    pub status: RunStatus,
    pub trigger: RunTriggerKind,
    pub scope: String,
    /// When the `Run` was queued: a retry comes after the request it repeats, which is its `triggered_at`.
    pub created_at: Timestamp,
    pub triggered_at: Timestamp,
    pub retry: bool,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// Input, cache write and output: what the `Budget` counts. Only in a terminal status.
    pub tokens: Option<i64>,
    pub href: Option<String>,
    /// The JSON of the "Detalhes do `Run`" panel and the error, only for a reader of the conversation.
    pub details_url: Option<String>,
    pub error: Option<String>,
    /// The start of the request and the newest retry, also only for a reader of the conversation.
    pub asked: Option<String>,
    pub last_retry: Option<LastRetry>,
}

/// The `Run`s of `agent` in the conversations `member` reads now. The reading filter runs before the page is cut.
pub async fn of_agent(
    member: &Member,
    agent: &Agent,
    timezone: &str,
    status: Option<RunStatus>,
    page: i64,
) -> laravel::Result<RunsPage> {
    let (member_id, workspace_id, agent_id) = (member.id, member.workspace_id, agent.id);
    let status = status.map_or("", RunStatus::as_str);
    let (limit, offset) = (PAGE + 1, offset_of(page));
    let found: Vec<(i64, bool)> = db::query!(
        "SELECT ru.id, TRUE
         FROM runs ru
         JOIN channels c ON c.id = ru.channel_id
         JOIN channels r ON r.id = coalesce(c.root_channel_id, c.id)
         WHERE ru.agent_id = {agent_id}
           AND ({status} = '' OR ru.status = {status})
           AND r.workspace_id = {workspace_id}
           AND ((r.kind = 'channel' AND r.visibility = 'public')
                OR EXISTS (SELECT 1 FROM channel_participants p
                           WHERE p.channel_id = r.id AND p.member_id = {member_id}))
         ORDER BY ru.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64, bool)>()
    .await?;

    let mut listed = rows(found).await?;
    listed.totals = match laravel::config().section::<Features>().run_totals {
        true => Some(agent_totals(member, agent, timezone).await?),
        false => None,
    };

    Ok(listed)
}

/// The `Run`s of `device` in this `Workspace`, whoever's conversation they are in. Only `member` reads the `readable` flag.
pub async fn of_device(
    member: &Member,
    device: &Device,
    timezone: &str,
    status: Option<RunStatus>,
    page: i64,
) -> laravel::Result<RunsPage> {
    let (member_id, workspace_id, device_id) = (member.id, member.workspace_id, device.id);
    let status = status.map_or("", RunStatus::as_str);
    let (limit, offset) = (PAGE + 1, offset_of(page));
    let found: Vec<(i64, bool)> = db::query!(
        "SELECT ru.id,
                ((r.kind = 'channel' AND r.visibility = 'public')
                 OR EXISTS (SELECT 1 FROM channel_participants p
                            WHERE p.channel_id = r.id AND p.member_id = {member_id}))
         FROM runs ru
         JOIN agents a ON a.id = ru.agent_id
         JOIN device_grants g
           ON g.id = CASE WHEN ru.started_at IS NULL THEN a.device_grant_id ELSE ru.device_grant_id END
         JOIN channels c ON c.id = ru.channel_id
         JOIN channels r ON r.id = coalesce(c.root_channel_id, c.id)
         WHERE g.device_id = {device_id}
           AND g.workspace_id = {workspace_id}
           AND ({status} = '' OR ru.status = {status})
         ORDER BY ru.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64, bool)>()
    .await?;

    let mut listed = rows(found).await?;
    listed.totals = match laravel::config().section::<Features>().run_totals {
        true => Some(device_totals(member, device, timezone).await?),
        false => None,
    };

    Ok(listed)
}

/// The window of the `Agent` tab: the window of its `Budget`, else the week.
fn agent_window(agent: &Agent) -> BudgetWindow {
    match (agent.budget_tokens, agent.budget_window) {
        (Some(_), Some(window)) => window,
        _ => BudgetWindow::Weekly,
    }
}

/// The counts and tokens of the `Run`s of `agent` in the conversations `member` reads now, in the window now.
async fn agent_totals(member: &Member, agent: &Agent, timezone: &str) -> laravel::Result<RunTotals> {
    let window = agent_window(agent);
    let (since, until) = window_bounds(window, timezone)?;
    let (member_id, workspace_id, agent_id) = (member.id, member.workspace_id, agent.id);
    let counted = db::query!(
        "SELECT ru.status, COUNT(*), SUM(ru.input_tokens + ru.cache_write_tokens + ru.output_tokens)::bigint
         FROM runs ru
         JOIN channels c ON c.id = ru.channel_id
         JOIN channels r ON r.id = coalesce(c.root_channel_id, c.id)
         WHERE ru.agent_id = {agent_id}
           AND COALESCE(ru.started_at, ru.triggered_at) >= {since}
           AND COALESCE(ru.started_at, ru.triggered_at) < {until}
           AND r.workspace_id = {workspace_id}
           AND ((r.kind = 'channel' AND r.visibility = 'public')
                OR EXISTS (SELECT 1 FROM channel_participants p
                           WHERE p.channel_id = r.id AND p.member_id = {member_id}))
         GROUP BY ru.status
         ORDER BY ru.status"
    )
    .select_as::<(RunStatus, i64, i64)>()
    .await?;

    Ok(totals(window, counted))
}

/// The counts and tokens of the `Run`s of `device` in this `Workspace` in the week now.
async fn device_totals(member: &Member, device: &Device, timezone: &str) -> laravel::Result<RunTotals> {
    let window = BudgetWindow::Weekly;
    let (since, until) = window_bounds(window, timezone)?;
    let (workspace_id, device_id) = (member.workspace_id, device.id);
    let counted = db::query!(
        "SELECT ru.status, COUNT(*), SUM(ru.input_tokens + ru.cache_write_tokens + ru.output_tokens)::bigint
         FROM runs ru
         JOIN agents a ON a.id = ru.agent_id
         JOIN device_grants g
           ON g.id = CASE WHEN ru.started_at IS NULL THEN a.device_grant_id ELSE ru.device_grant_id END
         WHERE g.device_id = {device_id}
           AND g.workspace_id = {workspace_id}
           AND COALESCE(ru.started_at, ru.triggered_at) >= {since}
           AND COALESCE(ru.started_at, ru.triggered_at) < {until}
         GROUP BY ru.status
         ORDER BY ru.status"
    )
    .select_as::<(RunStatus, i64, i64)>()
    .await?;

    Ok(totals(window, counted))
}

/// The `[start, end)` instants of the window that holds now, in the zone of the `Workspace`.
fn window_bounds(window: BudgetWindow, timezone: &str) -> laravel::Result<(Timestamp, Timestamp)> {
    let now = laravel::now().timestamp();

    Ok((window_start(window, now, timezone)?, window_end(window, now, timezone)?))
}

fn totals(window: BudgetWindow, counted: Vec<(RunStatus, i64, i64)>) -> RunTotals {
    let tokens = counted.iter().map(|&(_, _, tokens)| tokens).sum();
    let statuses = counted
        .into_iter()
        .map(|(status, count, _)| StatusCount { status, count })
        .collect();

    RunTotals {
        window,
        statuses,
        tokens,
    }
}

pub(crate) fn offset_of(page: i64) -> i64 {
    (page.clamp(1, MAX_PAGE) - 1) * PAGE
}

/// Builds the rows of the `(id, readable)` pairs of one page, in their order; the extra pair only says there is a next page.
async fn rows(found: Vec<(i64, bool)>) -> laravel::Result<RunsPage> {
    let has_more = found.len() as i64 > PAGE;
    let found = &found[..found.len().min(PAGE as usize)];
    let ids: Vec<i64> = found.iter().map(|(id, _)| *id).collect();
    let runs = Run::query()
        .with(Run::channel)
        .filter(Run::id.is_in(&ids))
        .get()
        .await?;
    let kinds = trigger_kinds(&runs).await?;
    let read_ids: Vec<i64> = found
        .iter()
        .filter(|(_, readable)| *readable)
        .map(|(id, _)| *id)
        .collect();
    let mut requests = requests_of(&read_ids).await?;
    let mut retries = last_retries(&read_ids).await?;
    let root_ids: Vec<i64> = runs.iter().filter_map(|run| run.channel.root_channel_id).collect();
    let roots: HashMap<i64, Channel> = Channel::query()
        .filter(Channel::id.is_in(&root_ids))
        .get()
        .await?
        .into_iter()
        .map(|root| (root.id, root))
        .collect();
    let mut by_id: HashMap<i64, Run> = runs.into_iter().map(|run| (run.id, run)).collect();

    let mut page = Vec::with_capacity(found.len());
    for &(id, readable) in found {
        let Some(run) = by_id.remove(&id) else {
            continue;
        };
        let root: &Channel = match run.channel.root_channel_id.and_then(|root_id| roots.get(&root_id)) {
            Some(root) => root,
            None => &run.channel,
        };
        let scope = queue_label(&run.channel, root);
        let href = match readable {
            true => Some(run.channel.message_href(run.message_id).await?),
            false => None,
        };
        page.push(RunRow {
            id: run.id,
            agent_name: run.agent_name.clone(),
            status: run.status,
            trigger: kinds.get(&run.id).copied().unwrap_or(RunTriggerKind::Message),
            scope,
            created_at: run.created_at,
            triggered_at: run.triggered_at,
            retry: run.retry_of_id.is_some(),
            started_at: run.started_at,
            finished_at: run.finished_at,
            tokens: run
                .status
                .is_terminal()
                .then_some(run.input_tokens + run.cache_write_tokens + run.output_tokens),
            href,
            details_url: readable.then(|| {
                format!(
                    "/workspaces/{}/channels/{}/runs/{}",
                    run.channel.workspace_id, run.channel_id, run.id
                )
            }),
            error: run.error.clone().filter(|_| readable),
            asked: requests.remove(&run.id),
            last_retry: retries.remove(&run.id),
        });
    }

    Ok(RunsPage {
        runs: page,
        has_more,
        totals: None,
    })
}

/// The start of the first `Message` that asked for each `Run`, in one line. A `Task` notice asks nothing in words.
async fn requests_of(run_ids: &[i64]) -> laravel::Result<HashMap<i64, String>> {
    if run_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let found: Vec<(i64, String)> = db::query!(
        "SELECT DISTINCT ON (t.run_id) t.run_id, left(m.body, 1000)
         FROM run_triggers t
         JOIN messages m ON m.id = t.message_id
         WHERE t.run_id IN ({...run_ids}) AND m.deleted_at IS NULL AND m.notice IS NULL
         ORDER BY t.run_id, m.id"
    )
    .select_as::<(i64, String)>()
    .await?;

    Ok(found
        .into_iter()
        .filter_map(|(run_id, body)| {
            let line = readable(&body).split_whitespace().collect::<Vec<_>>().join(" ");

            (!line.is_empty()).then(|| (run_id, line.chars().take(ASKED).collect()))
        })
        .collect())
}
