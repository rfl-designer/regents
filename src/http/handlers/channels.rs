use std::collections::HashSet;

use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::actions::channel_roots;
use crate::actions::channels::{ChannelError, create_channel};
use crate::actions::mentions::handle_of;
use crate::actions::notification_levels::effective_level;
use crate::actions::runs::{active_agent_ids, activities};
use crate::actions::tasks::BoardPayload;
use crate::actions::threads::thread_agent_ids;
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{
    Agent, AgentActivity, AgentChannelParticipant, AgentSession, Channel, ChannelParticipant, ChannelVisibility,
    ConversationKind, Device, DeviceGrant, DirectInfo, Locale, Member, Message, MessagePage, MessagePayload,
    ReadMarker, Task, can_configure,
};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreChannel {
    #[validate(required.message("Informe o nome do canal."))]
    pub name: String,
    pub visibility: ChannelVisibility,
}

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    let joined: HashSet<i64> = ChannelParticipant::query()
        .filter(ChannelParticipant::member_id.eq(current.member.id))
        .get()
        .await?
        .into_iter()
        .map(|participant| participant.channel_id)
        .collect();
    let channels: Vec<_> = Channel::query()
        .filter(
            Channel::workspace_id.eq(current.workspace.id)
                & Channel::visibility.eq(ChannelVisibility::Public)
                & Channel::kind.eq(ConversationKind::Channel),
        )
        .order_by(Channel::name)
        .get()
        .await?
        .into_iter()
        .map(
            |channel| json!({ "id": channel.id, "name": channel.name, "is_participant": joined.contains(&channel.id) }),
        )
        .collect();

    Ok(inertia::render(
        "channels/Index",
        props! {
            shell => shell_props(&current).await?,
            channels => channels,
        },
    ))
}

pub async fn store(current: CurrentMember, Valid(form): Valid<StoreChannel>) -> laravel::Result<Redirect> {
    match create_channel(&current.member, &form.name, form.visibility).await {
        Ok(channel) => Ok(redirect(current.workspace.id, channel.id)),
        Err(ChannelError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with("name", refusal.to_string()).into()),
    }
}

#[laravel::query]
pub struct ShowQuery {
    pub thread: Option<i64>,
    pub task: Option<i64>,
    /// A `Message` of this conversation or of one of its `Thread`s that a search opens in its context.
    pub message: Option<i64>,
}

pub async fn show(
    mut current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Query(query): Query<ShowQuery>,
) -> laravel::Result<Page> {
    let (channel, is_participant) = current.visible_channel(id).await?;
    laravel::abort_if(channel.kind == ConversationKind::Thread, 404)?;

    let (user, member) = (&mut current.user, &mut current.member);
    update!(user {
        last_workspace_id: current.workspace.id
    })
    .await?;
    update!(member {
        last_channel_id: channel.id
    })
    .await?;

    let is_direct = channel.kind == ConversationKind::Direct;
    let direct = match is_direct {
        true => Some(DirectInfo::of(&channel).await?),
        false => None,
    };
    let addable_members = match (channel.visibility, is_participant && !is_direct) {
        (ChannelVisibility::Private, true) => addable_members(current.workspace.id, channel.id).await?,
        _ => Vec::new(),
    };
    let (notification_level, members) = match is_participant {
        true => (
            json!(effective_level(&current.member, &channel).await?),
            mentionable_members(channel.id, current.member.id).await?,
        ),
        false => (serde_json::Value::Null, Vec::new()),
    };
    let (agents, addable_agents) = match is_participant && !is_direct {
        true => channel_agents(current.workspace.id, channel.id).await?,
        false => Default::default(),
    };
    let (focus, replied) = match focused(&channel, query.message).await? {
        Some((message, conversation)) if conversation.id == channel.id => (Some(message.sequence), None),
        Some((message, conversation)) => (
            None,
            conversation.parent_message_id.map(|parent| (parent, message.sequence)),
        ),
        None => (None, None),
    };
    // A `Member` who has not joined a public `Channel` reads it: the page has the `Message`s and no composer.
    let page = match focus {
        Some(sequence) => MessagePage::around(&channel, sequence, &current.member, current.user.language()).await?,
        None => MessagePage::before(&channel, None, &current.member, current.user.language()).await?,
    };
    let read_marker = match is_participant {
        true => read_marker(current.member.id, channel.id).await?,
        false => serde_json::Value::Null,
    };
    let session_agent_ids: Vec<i64> = match is_participant {
        true => {
            let ids = AgentSession::query()
                .filter(AgentSession::channel_id.eq(channel.id))
                .order_by(AgentSession::id)
                .get()
                .await?
                .into_iter()
                .map(|session| session.agent_id)
                .collect();
            own_maestro_session(ids, channel.id, current.member.id).await?
        }
        false => Vec::new(),
    };
    let thread = match query.thread.or(replied.map(|(parent, _)| parent)) {
        Some(parent_id) => {
            let focus = replied
                .filter(|(parent, _)| *parent == parent_id)
                .map(|(_, sequence)| sequence);
            open_thread(&current.member, current.user.language(), &channel, parent_id, focus).await?
        }
        None => serde_json::Value::Null,
    };

    let board = match is_participant && !is_direct {
        true => BoardPayload::of(&channel, &current.member).await?,
        false => None,
    };
    let channel_roots =
        match is_participant && channel.kind == ConversationKind::Channel && current.member.can_manage_agents() {
            true => json!(channel_roots::rows(&channel).await?),
            false => serde_json::Value::Null,
        };
    let task = match (&board, query.task) {
        (Some(board), Some(task_id)) => open_task(&current.member, current.user.language(), board.id, task_id).await?,
        _ => serde_json::Value::Null,
    };

    Ok(inertia::render(
        "channels/Show",
        props! {
            board => board,
            channel_roots => channel_roots,
            task => task,
            can_create_board => is_participant && !is_direct && can_configure(&current.member, &channel),
            shell => shell_props(&current).await?,
            conversation => json!({
                "channel": {
                    "id": channel.id,
                    "name": channel.name,
                    "visibility": channel.visibility,
                    "kind": channel.kind,
                    "direct": direct,
                    "is_participant": is_participant,
                },
                "messages": page.messages,
                "has_older": page.has_older,
                "read_marker": read_marker,
                "thread": thread,
                "addable_members": addable_members,
                "notification_level": notification_level,
                "members": members,
                "agents": agents,
                "addable_agents": addable_agents,
                "session_agent_ids": session_agent_ids,
            }),
        },
    ))
}

/// The drawer of a `Task`: its `Thread` and where a reviewer may send it back. A `Task` of another `Board` gives none.
async fn open_task(member: &Member, locale: Locale, board_id: i64, id: i64) -> laravel::Result<serde_json::Value> {
    let Some(task) = Task::query()
        .filter(Task::id.eq(id) & Task::board_id.eq(board_id))
        .first()
        .await?
    else {
        return Ok(serde_json::Value::Null);
    };
    let thread = Channel::find_or_fail(task.channel_id).await?;
    let page = MessagePage::before(&thread, None, member, locale).await?;

    Ok(json!({
        "id": task.id,
        "thread_id": thread.id,
        "messages": page.messages,
        "has_older": page.has_older,
        "read_marker": read_marker(member.id, thread.id).await?,
        "notification_level": effective_level(member, &thread).await?,
    }))
}

/// The `Message` `id` that a search opens, with its conversation, when it is in `channel` or in one of its `Thread`s.
async fn focused(channel: &Channel, id: Option<i64>) -> laravel::Result<Option<(Message, Channel)>> {
    let Some(message) = Message::find(id.unwrap_or_default()).await? else {
        return Ok(None);
    };
    let conversation = Channel::find_or_fail(message.channel_id).await?;
    let inside = conversation.id == channel.id || conversation.root_channel_id == Some(channel.id);

    Ok(inside.then_some((message, conversation)))
}

/// The drawer of the `Thread` of the `Message` `parent_id` of `conversation`; `id` is null before the first reply.
/// A `Message` of another conversation gives no drawer.
async fn open_thread(
    member: &Member,
    locale: Locale,
    conversation: &Channel,
    parent_id: i64,
    focus: Option<i64>,
) -> laravel::Result<serde_json::Value> {
    let Some(parent) = MessagePayload::find(conversation, parent_id, member, locale).await? else {
        return Ok(serde_json::Value::Null);
    };
    let thread = Channel::query()
        .filter(Channel::parent_message_id.eq(parent_id))
        .first()
        .await?;
    let (page, marker) = match &thread {
        Some(thread) => (
            match focus {
                Some(sequence) => MessagePage::around(thread, sequence, member, locale).await?,
                None => MessagePage::before(thread, None, member, locale).await?,
            },
            read_marker(member.id, thread.id).await?,
        ),
        None => (MessagePage::default(), serde_json::Value::Null),
    };

    let agent_ids = thread_agent_ids(conversation, &Message::find_or_fail(parent_id).await?, thread.as_ref()).await?;
    let agent_ids = match &thread {
        Some(thread) => own_maestro_session(agent_ids, thread.id, member.id).await?,
        None => agent_ids,
    };
    let notification_level = match &thread {
        Some(thread) => json!(effective_level(member, thread).await?),
        None => serde_json::Value::Null,
    };

    Ok(json!({
        "parent": parent,
        "id": thread.map(|thread| thread.id),
        "agent_ids": agent_ids,
        "notification_level": notification_level,
        "messages": page.messages,
        "has_older": page.has_older,
        "read_marker": marker,
    }))
}

/// The other active `Member`s of the conversation, by name, with the `@handle` that mentions each.
async fn mentionable_members(channel_id: i64, own_member_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let members = db::query!(
        "SELECT members.id, users.name, users.email FROM channel_participants
         JOIN members ON members.id = channel_participants.member_id
         JOIN users ON users.id = members.user_id
         WHERE channel_participants.channel_id = {channel_id}
           AND members.removed_at IS NULL AND members.id <> {own_member_id}
         ORDER BY users.name, members.id"
    )
    .select_as::<(i64, String, String)>()
    .await?;

    Ok(members
        .into_iter()
        .map(|(id, name, email)| (id, handle_of(&name, &email, id), name))
        .map(|(id, handle, name)| json!({ "id": id, "name": name, "handle": handle }))
        .collect())
}

/// The active `Member`s of the `Workspace` outside the `Channel`, by name.
async fn addable_members(workspace_id: i64, channel_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let members = db::query!(
        "SELECT members.id, users.name FROM members
         JOIN users ON users.id = members.user_id
         WHERE members.workspace_id = {workspace_id}
           AND members.removed_at IS NULL
           AND NOT EXISTS (SELECT 1 FROM channel_participants
                           WHERE channel_id = {channel_id} AND member_id = members.id)
         ORDER BY users.name, members.id"
    )
    .select_as::<(i64, String)>()
    .await?;

    Ok(members
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect())
}

/// The `Agent`s in the `Channel` (active or paused) and the active ones of the `Workspace` outside it, by name.
async fn channel_agents(
    workspace_id: i64,
    channel_id: i64,
) -> laravel::Result<(Vec<serde_json::Value>, Vec<serde_json::Value>)> {
    let inside: HashSet<i64> = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel_id))
        .get()
        .await?
        .into_iter()
        .map(|participant| participant.agent_id)
        .collect();
    let activities = activities(workspace_id).await?;
    let active_runs = active_agent_ids(channel_id).await?;
    let mut agents = Agent::query()
        .with(Agent::device_grant.with(DeviceGrant::device.with(Device::user)))
        .filter(Agent::workspace_id.eq(workspace_id) & Agent::active())
        .order_by(Agent::name)
        .get()
        .await?;
    agents.sort_by(|a, b| a.name.cmp(&b.name));

    let (agents, others): (Vec<_>, Vec<_>) = agents.into_iter().partition(|agent| inside.contains(&agent.id));
    let listed = agents
        .iter()
        .map(|agent| {
            let device = agent.device_grant.as_ref().map(|grant| &grant.device);
            json!({
                "id": agent.id,
                "name": agent.name,
                "description": agent.description,
                "kit": agent.kit(),
                "cli": agent.cli,
                "paused": agent.is_paused(),
                "activity": activities.get(&agent.id).copied().unwrap_or(AgentActivity::Idle),
                "has_active_run": active_runs.contains(&agent.id),
                "is_maestro": agent.is_maestro,
                "device": device.map(|device| json!({ "name": device.name, "state": device.state })),
                "owner_name": device.map(|device| &device.user.name),
            })
        })
        .collect();
    // The `Maestro` is in every `Channel` already: nobody adds it.
    let addable = others
        .iter()
        .filter(|agent| !agent.is_paused() && !agent.is_maestro)
        .map(|agent| {
            let device = agent.device_grant.as_ref().map(|grant| &grant.device);
            json!({
                "id": agent.id,
                "name": agent.name,
                "kit": agent.kit(),
                "cli": agent.cli,
                "device_name": device.map(|device| &device.name),
                "owner_name": device.map(|device| &device.user.name),
            })
        })
        .collect();

    Ok((listed, addable))
}

async fn read_marker(member_id: i64, channel_id: i64) -> laravel::Result<serde_json::Value> {
    let sequence = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member_id) & ReadMarker::channel_id.eq(channel_id))
        .first()
        .await?
        .and_then(|marker| marker.last_read_sequence);
    let message_id = match sequence {
        Some(sequence) => Message::query()
            .filter(Message::channel_id.eq(channel_id) & Message::sequence.eq(sequence))
            .first()
            .await?
            .map(|message| message.id),
        None => None,
    };

    Ok(json!({ "sequence": sequence, "message_id": message_id }))
}

/// The page of the `Channel` with its `Board` open.
pub fn board_redirect(workspace_id: i64, channel_id: i64) -> Redirect {
    Redirect::to(format!("/workspaces/{workspace_id}/channels/{channel_id}?view=board"))
}

pub fn redirect(workspace_id: i64, channel_id: i64) -> Redirect {
    Redirect::to(format!("/workspaces/{workspace_id}/channels/{channel_id}"))
}

/// The "Reiniciar" menu lists the `Maestro` only for a `Member` with a `Session` of their own with it in the scope: each
/// `Member` resets only their own (Spec 4.2).
async fn own_maestro_session(mut agent_ids: Vec<i64>, channel_id: i64, member_id: i64) -> laravel::Result<Vec<i64>> {
    let mut seen = HashSet::new();
    agent_ids.retain(|id| seen.insert(*id));
    if agent_ids.is_empty() {
        return Ok(agent_ids);
    }
    let maestros: Vec<i64> = Agent::query()
        .filter(Agent::id.is_in(&agent_ids) & Agent::is_maestro.eq(true))
        .get()
        .await?
        .into_iter()
        .map(|agent| agent.id)
        .collect();
    for maestro_id in maestros {
        let own = AgentSession::query()
            .filter(
                AgentSession::agent_id.eq(maestro_id)
                    & AgentSession::channel_id.eq(channel_id)
                    & AgentSession::origin_member_id.eq(member_id),
            )
            .exists()
            .await?;
        if !own {
            agent_ids.retain(|id| *id != maestro_id);
        }
    }

    Ok(agent_ids)
}
