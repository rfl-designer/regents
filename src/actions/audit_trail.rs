//! The reading of the `AuditEvent`s: the "Auditoria" of a `Workspace` for its `Owner` and `Admin`, and the tab of a
//! `Device` for its owner. Both pages hold 50 rows, the newest first, and carry the values as they were written.

use std::collections::{HashMap, HashSet};

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::{Value, json};

use crate::actions::audit_events::HOST_CLI;
use crate::actions::run_tabs::{PAGE, offset_of};
use crate::features::Features;
use crate::models::{
    Agent, AgentSecret, AuditAction, AuditEvent, AuditSubject, Channel, ChannelParticipant, ChannelVisibility,
    ConversationKind, Device, DeviceGrant, Invitation, Locale, McpServer, Member, Message, Routine, Task, Workspace,
};
use crate::support::i18n::tr;

/// The author id of the host CLI in the filter: no `User` has it.
const HOST_AUTHOR: i64 = -1;

/// The filters of the "Auditoria": the type, the author's `User` id, and the first and last day as `YYYY-MM-DD`.
#[derive(Default)]
pub struct Filters {
    pub subject: Option<AuditSubject>,
    pub author: Option<i64>,
    pub after: Option<String>,
    pub before: Option<String>,
}

#[derive(Serialize)]
pub struct AuditPage {
    pub rows: Vec<AuditRow>,
    pub has_more: bool,
}

impl AuditPage {
    /// The page as a reader of `locale` sees it: the reason of a pause that Regents wrote is in their language.
    pub fn localized(mut self, locale: Locale) -> Self {
        for row in self.rows.iter_mut().filter(|row| row.author == HOST_CLI) {
            row.author = tr(locale, HOST_CLI).into_owned();
        }
        for value in self
            .rows
            .iter_mut()
            .flat_map(|row| [&mut row.before, &mut row.after])
            .flatten()
        {
            if let Some(Value::String(reason)) = value.get_mut("pause_reason") {
                *reason = tr(locale, reason).into_owned();
            }
        }

        self
    }
}

/// Stands in for what only the readers of a conversation see: the page says it in words.
const HIDDEN: &str = "regents:hidden";

/// An `AuditEvent` as the pages list it: the names are the copies written with it, the values are its `before` and
/// `after`, without what belongs to a conversation `reader` does not read.
#[derive(Serialize)]
pub struct AuditRow {
    pub id: i64,
    pub author: String,
    pub subject_type: AuditSubject,
    pub subject_name: String,
    pub action: AuditAction,
    pub before: Option<Value>,
    pub after: Option<Value>,
    /// "Por meio de": the `Agent`s the change came through; empty for a change of the screen.
    pub via: Vec<String>,
    pub created_at: Timestamp,
    /// The page of the subject, when it still exists and `reader` opens it; `null` otherwise.
    pub href: Option<String>,
}

#[derive(Serialize)]
pub struct Author {
    pub id: i64,
    pub name: String,
}

/// The events of the `Workspace` that pass the filters. A day is read in the timezone of the `Workspace`.
pub async fn workspace_page(
    workspace: &Workspace,
    reader: &Member,
    filters: &Filters,
    page: i64,
) -> laravel::Result<AuditPage> {
    let workspace_id = workspace.id;
    let timezone = workspace.timezone.as_str();
    let subject = filters.subject.map_or("", AuditSubject::as_str);
    let author = filters.author.unwrap_or(0);
    let after = filters.after.as_deref().unwrap_or("");
    let before = filters.before.as_deref().unwrap_or("");
    let (limit, offset) = (PAGE + 1, offset_of(page));
    let found: Vec<(i64,)> = db::query!(
        "SELECT e.id
         FROM audit_events e
         WHERE e.workspace_id = {workspace_id}
           AND ({subject} = '' OR e.subject_type = {subject})
           AND ({author} = 0 OR coalesce(e.user_id, {HOST_AUTHOR}) = {author})
           AND ({after} = '' OR CAST(e.created_at AT TIME ZONE 'UTC' AT TIME ZONE {timezone} AS date) >= CAST({after} AS date))
           AND ({before} = '' OR CAST(e.created_at AT TIME ZONE 'UTC' AT TIME ZONE {timezone} AS date) <= CAST({before} AS date))
         ORDER BY e.created_at DESC, e.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64,)>()
    .await?;

    rows(workspace.id, reader, found.into_iter().map(|(id,)| id).collect()).await
}

/// The events of the `Device` that its owner reads in this `Workspace`: the `Device`'s own, the ones written before
/// any `Workspace` had a grant of it, and those of its grants in this `Workspace`.
pub async fn device_page(
    workspace: &Workspace,
    reader: &Member,
    device: &Device,
    page: i64,
) -> laravel::Result<AuditPage> {
    let (workspace_id, device_id) = (workspace.id, device.id);
    let (device_kind, grant_kind, budget_kind) = (
        AuditSubject::Device.as_str(),
        AuditSubject::DeviceGrant.as_str(),
        AuditSubject::DeviceGrantBudget.as_str(),
    );
    let (limit, offset) = (PAGE + 1, offset_of(page));
    let found: Vec<(i64,)> = db::query!(
        "SELECT e.id
         FROM audit_events e
         WHERE (e.subject_type = {device_kind}
                AND e.subject_id = {device_id}
                AND (e.workspace_id = {workspace_id} OR e.workspace_id IS NULL))
            OR (e.workspace_id = {workspace_id}
                AND e.subject_type IN ({grant_kind}, {budget_kind})
                AND e.subject_id IN (SELECT g.id FROM device_grants g
                                     WHERE g.device_id = {device_id} AND g.workspace_id = {workspace_id}))
         ORDER BY e.created_at DESC, e.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64,)>()
    .await?;

    rows(workspace.id, reader, found.into_iter().map(|(id,)| id).collect()).await
}

/// The authors of the events of the `Workspace`, for the filter of the "Auditoria".
pub async fn authors(workspace: &Workspace) -> laravel::Result<Vec<Author>> {
    let workspace_id = workspace.id;
    let found: Vec<(i64, String)> = db::query!(
        "SELECT coalesce(user_id, {HOST_AUTHOR}), max(user_name)
         FROM audit_events
         WHERE workspace_id = {workspace_id}
         GROUP BY 1
         ORDER BY max(user_name)"
    )
    .select_as::<(i64, String)>()
    .await?;

    Ok(found.into_iter().map(|(id, name)| Author { id, name }).collect())
}

/// Builds the page from the ids of its filtered rows, in their order. The extra id only says there is a next page.
async fn rows(workspace_id: i64, reader: &Member, mut ids: Vec<i64>) -> laravel::Result<AuditPage> {
    let has_more = ids.len() as i64 > PAGE;
    ids.truncate(PAGE as usize);
    let mut by_id: HashMap<i64, AuditEvent> = AuditEvent::query()
        .filter(AuditEvent::id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|event| (event.id, event))
        .collect();
    let events: Vec<AuditEvent> = ids.iter().filter_map(|id| by_id.remove(id)).collect();
    let pages = subject_pages(workspace_id, reader, &events).await?;

    let hidden = hidden_events(reader, &events).await?;
    let rows = events
        .into_iter()
        .map(|event| AuditRow {
            before: event.before.map(|json| shown(json.0, hidden.contains(&event.id))),
            after: event.after.map(|json| shown(json.0, hidden.contains(&event.id))),
            subject_name: match matches!(event.subject_type, AuditSubject::Routine | AuditSubject::ChannelRoot)
                && hidden.contains(&event.id)
            {
                true => HIDDEN.to_owned(),
                false => event.subject_name,
            },
            href: pages.get(&(event.subject_type.as_str(), event.subject_id)).cloned(),
            id: event.id,
            author: event.user_name,
            via: event.via.map(|via| via.0).unwrap_or_default(),
            subject_type: event.subject_type,
            action: event.action,
            created_at: event.created_at,
        })
        .collect();

    Ok(AuditPage { rows, has_more })
}

/// The ids of the events about a conversation that `reader` does not read: the ones that wrote its `channel_id`, and
/// every one of a `Routine`, by the destination it has now or had when it was removed.
async fn hidden_events(reader: &Member, events: &[AuditEvent]) -> laravel::Result<HashSet<i64>> {
    let routine_ids: Vec<i64> = events
        .iter()
        .filter(|event| event.subject_type == AuditSubject::Routine)
        .map(|event| event.subject_id)
        .collect();
    let mut destinations: HashMap<i64, i64> = Routine::query()
        .filter(Routine::id.is_in(&routine_ids))
        .get()
        .await?
        .into_iter()
        .map(|routine| (routine.id, routine.channel_id))
        .collect();
    let removed = AuditEvent::query()
        .filter(
            AuditEvent::subject_type.eq(AuditSubject::Routine)
                & AuditEvent::action.eq(AuditAction::Removed)
                & AuditEvent::subject_id.is_in(&routine_ids),
        )
        .get()
        .await?;
    for event in &removed {
        destinations.extend(written_channels(event).map(|channel_id| (event.subject_id, channel_id)));
    }

    let about: Vec<(i64, Vec<i64>)> = events
        .iter()
        .filter_map(|event| {
            let is_routine = event.subject_type == AuditSubject::Routine;
            let mut channels: Vec<i64> = written_channels(event).collect();
            channels.extend(destinations.get(&event.subject_id).filter(|_| is_routine));

            (is_routine || !channels.is_empty()).then_some((event.id, channels))
        })
        .collect();
    let channel_ids: Vec<i64> = about.iter().flat_map(|(_, channels)| channels.clone()).collect();
    let open = readable_ids(reader, &channel_ids).await?;

    Ok(about
        .into_iter()
        .filter(|(_, channels)| channels.is_empty() || !channels.iter().all(|id| open.contains(id)))
        .map(|(id, _)| id)
        .collect())
}

fn written_channels(event: &AuditEvent) -> impl Iterator<Item = i64> {
    [&event.before, &event.after]
        .into_iter()
        .flatten()
        .filter_map(|json| json.0.get("channel_id")?.as_i64())
}

/// The values the page gets: never the `channel_id`, and a mark in place of the text and the names of a `hidden`
/// conversation and its `Routine`.
fn shown(mut value: Value, hidden: bool) -> Value {
    if let Some(fields) = value.as_object_mut() {
        fields.remove("channel_id");
        if hidden {
            for key in ["name", "instruction", "channel"] {
                if let Some(field) = fields.get_mut(key) {
                    *field = json!(HIDDEN);
                }
            }
        }
    }

    value
}

/// The page each subject of `events` opens for `reader`, keyed by the subject type and id. Each type is read in one query.
async fn subject_pages(
    workspace_id: i64,
    reader: &Member,
    events: &[AuditEvent],
) -> laravel::Result<HashMap<(&'static str, i64), String>> {
    let mut pages = HashMap::new();
    if !laravel::config().section::<Features>().audit_links {
        return Ok(pages);
    }
    let mut kinds: Vec<AuditSubject> = Vec::new();
    for event in events {
        if !kinds.contains(&event.subject_type) {
            kinds.push(event.subject_type);
        }
    }
    for kind in kinds {
        let ids: Vec<i64> = events
            .iter()
            .filter(|event| event.subject_type == kind)
            .map(|event| event.subject_id)
            .collect();
        for (id, href) in pages_of(kind, workspace_id, reader, &ids).await? {
            pages.insert((kind.as_str(), id), href);
        }
    }

    Ok(pages)
}

/// The `(id, href)` of the `ids` of one subject type that still exist and open for `reader`.
async fn pages_of(
    kind: AuditSubject,
    workspace_id: i64,
    reader: &Member,
    ids: &[i64],
) -> laravel::Result<Vec<(i64, String)>> {
    let base = format!("/workspaces/{workspace_id}");
    let found: Vec<(i64, String)> = match kind {
        AuditSubject::Agent | AuditSubject::AgentBudget => Agent::query()
            .filter(Agent::workspace_id.eq(workspace_id) & Agent::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .map(|agent| (agent.id, format!("{base}/agents/{}", agent.id)))
            .collect(),
        AuditSubject::AgentSecret => AgentSecret::query()
            .filter(AgentSecret::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .map(|secret| (secret.id, format!("{base}/agents/{}", secret.agent_id)))
            .collect(),
        AuditSubject::Device => Device::query()
            .filter(Device::id.is_in(ids) & Device::user_id.eq(reader.user_id))
            .get()
            .await?
            .into_iter()
            .map(|device| (device.id, format!("{base}/devices/{}", device.id)))
            .collect(),
        AuditSubject::DeviceGrant | AuditSubject::DeviceGrantBudget => DeviceGrant::query()
            .with(DeviceGrant::device)
            .filter(DeviceGrant::workspace_id.eq(workspace_id) & DeviceGrant::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .filter(|grant| grant.device.user_id == reader.user_id)
            .map(|grant| (grant.id, format!("{base}/devices/{}", grant.device_id)))
            .collect(),
        AuditSubject::Routine => {
            let routines = Routine::query()
                .filter(Routine::workspace_id.eq(workspace_id) & Routine::id.is_in(ids))
                .get()
                .await?;
            let channel_ids: Vec<i64> = routines.iter().map(|routine| routine.channel_id).collect();
            let open = readable_ids(reader, &channel_ids).await?;
            routines
                .into_iter()
                .filter(|routine| open.contains(&routine.channel_id))
                .map(|routine| (routine.id, format!("{base}/routines/{}", routine.id)))
                .collect()
        }
        AuditSubject::McpServer if reader.can_manage_agents() => McpServer::query()
            .filter(McpServer::workspace_id.eq(workspace_id) & McpServer::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .map(|server| (server.id, format!("{base}/mcp-servers")))
            .collect(),
        AuditSubject::Member => Member::query()
            .filter(Member::workspace_id.eq(workspace_id) & Member::removed_at.is_null() & Member::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .map(|member| (member.id, format!("{base}/members")))
            .collect(),
        AuditSubject::Invitation if reader.can_manage_invitations() => Invitation::query()
            .filter(Invitation::workspace_id.eq(workspace_id) & Invitation::id.is_in(ids))
            .get()
            .await?
            .into_iter()
            .map(|invitation| (invitation.id, format!("{base}/invitations")))
            .collect(),
        AuditSubject::Message => message_pages(reader, ids).await?,
        _ => Vec::new(),
    };

    Ok(found)
}

/// The `Message`s whose conversation `reader` reads now, each at its place in the conversation.
async fn message_pages(reader: &Member, ids: &[i64]) -> laravel::Result<Vec<(i64, String)>> {
    let messages = Message::query().filter(Message::id.is_in(ids)).get().await?;
    let channel_ids: Vec<i64> = messages.iter().map(|message| message.channel_id).collect();
    let channels: HashMap<i64, Channel> = readable_channels(reader, &channel_ids)
        .await?
        .into_iter()
        .map(|channel| (channel.id, channel))
        .collect();
    let task_threads: Vec<i64> = channels
        .values()
        .filter(|channel| channel.is_task_thread())
        .map(|channel| channel.id)
        .collect();
    let tasks: HashMap<i64, i64> = Task::query()
        .filter(Task::channel_id.is_in(&task_threads))
        .get()
        .await?
        .into_iter()
        .map(|task| (task.channel_id, task.id))
        .collect();

    Ok(messages
        .iter()
        .filter_map(|message| {
            let channel = channels.get(&message.channel_id)?;
            let href = channel.message_href_in(message.id, tasks.get(&channel.id).copied());

            Some((message.id, href))
        })
        .collect())
}

/// The ids among `ids` of the conversations `reader` reads now.
async fn readable_ids(reader: &Member, ids: &[i64]) -> laravel::Result<HashSet<i64>> {
    Ok(readable_channels(reader, ids)
        .await?
        .into_iter()
        .map(|channel| channel.id)
        .collect())
}

/// The conversations among `ids` that `reader` reads now: a public `Channel` of the `Workspace`, or one they take part in.
/// A `Thread` reads through its root, as `CurrentMember::reads` does.
async fn readable_channels(reader: &Member, ids: &[i64]) -> laravel::Result<Vec<Channel>> {
    let channels = Channel::query().filter(Channel::id.is_in(ids)).get().await?;
    let root_ids: Vec<i64> = channels.iter().map(|channel| channel.root_id()).collect();
    let roots: HashMap<i64, Channel> = Channel::query()
        .filter(Channel::id.is_in(&root_ids))
        .get()
        .await?
        .into_iter()
        .map(|root| (root.id, root))
        .collect();
    let participated: HashSet<i64> = ChannelParticipant::query()
        .filter(ChannelParticipant::member_id.eq(reader.id) & ChannelParticipant::channel_id.is_in(&root_ids))
        .get()
        .await?
        .into_iter()
        .map(|participant| participant.channel_id)
        .collect();

    Ok(channels
        .into_iter()
        .filter(|channel| {
            let Some(root) = roots.get(&channel.root_id()) else {
                return false;
            };
            let public = root.kind == ConversationKind::Channel && root.visibility == ChannelVisibility::Public;

            root.workspace_id == reader.workspace_id && (public || participated.contains(&root.id))
        })
        .collect())
}
