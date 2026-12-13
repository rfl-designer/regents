use std::borrow::Cow;

use laravel::model::{BelongsTo, Faker, HasMany, IntoCreate, Relation as _, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::models::{Agent, Device, DeviceGrant, Kit, Member, Task, Workspace};

#[model]
pub struct Channel {
    pub id: i64,
    pub workspace_id: i64,
    pub name: String,
    pub visibility: ChannelVisibility,
    #[default]
    pub kind: ConversationKind,
    pub direct_key: Option<String>,
    pub direct_agent_id: Option<i64>,
    pub root_channel_id: Option<i64>,
    pub parent_message_id: Option<i64>,
    pub creator_member_id: Option<i64>,
    #[default]
    pub last_sequence: i64,
    /// The `Run`s that `Agent`s fired in this conversation since its last `Message` of a `Member`.
    #[default]
    pub agent_chain: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[has_many]
    pub participants: HasMany<ChannelParticipant>,
}

impl Channel {
    /// The `Thread` of a `Task`, which replies to no `Message`.
    pub fn is_task_thread(&self) -> bool {
        self.kind == ConversationKind::Thread && self.parent_message_id.is_none()
    }

    /// The id of the conversation that holds this one: itself, except in a `Thread`.
    pub fn root_id(&self) -> i64 {
        self.root_channel_id.unwrap_or(self.id)
    }

    /// Where `message_id` of this conversation opens in its context: the `Thread` open on it, the `Task` of a `Task`
    /// `Thread`, or the conversation scrolled to it.
    pub async fn message_href(&self, message_id: i64) -> laravel::Result<String> {
        let task = match self.is_task_thread() {
            true => Task::query()
                .filter(Task::channel_id.eq(self.id))
                .first()
                .await?
                .map(|task| task.id),
            false => None,
        };

        Ok(self.message_href_in(message_id, task))
    }

    /// `message_href` with the `Task` of a task thread read by the caller, so a page reads all of them at once.
    pub fn message_href_in(&self, message_id: i64, task: Option<i64>) -> String {
        let channels = format!("/workspaces/{}/channels/{}", self.workspace_id, self.root_id());

        match (self.parent_message_id, self.is_task_thread()) {
            (Some(parent), _) => format!("{channels}?thread={parent}&message={message_id}#message-{message_id}"),
            (None, true) => match task {
                Some(task) => format!("{channels}?view=board&task={task}"),
                None => channels,
            },
            (None, false) => format!("{channels}?message={message_id}#message-{message_id}"),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ChannelVisibility {
    Public,
    Private,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ConversationKind {
    Channel,
    Direct,
    Thread,
}

#[derive(Clone, Debug, Serialize)]
pub struct DirectMember {
    pub id: i64,
    pub name: String,
    pub removed: bool,
}

#[derive(Clone, Debug, Serialize)]
pub struct DirectAgent {
    pub id: i64,
    pub name: String,
    pub kit: Kit,
    pub paused: bool,
    /// `None` for the `Maestro` before it is bound to a `Device`.
    pub device_name: Option<String>,
    pub owner_name: Option<String>,
}

/// The participants of a `DirectMessage`: its `Member`s by id, and the `Agent` of a `DirectMessage` with an `Agent`.
#[derive(Clone, Debug, Serialize)]
pub struct DirectInfo {
    pub members: Vec<DirectMember>,
    pub agent: Option<DirectAgent>,
}

/// What a client needs to tell the conversation of a `Message` apart.
#[derive(Clone, Debug, Serialize)]
pub struct ConversationRef {
    pub id: i64,
    pub root_id: i64,
    pub kind: ConversationKind,
    pub direct: Option<DirectInfo>,
    pub thread_parent_message_id: Option<i64>,
}

impl ConversationRef {
    /// A `Thread` takes its `direct` from the root, so the people of a `DirectMessage` stay known inside its `Thread`s.
    pub async fn of(conversation: &Channel) -> laravel::Result<Self> {
        let root = match conversation.root_channel_id {
            Some(root_id) => Cow::Owned(Channel::find_or_fail(root_id).await?),
            None => Cow::Borrowed(conversation),
        };
        let direct = match root.kind {
            ConversationKind::Direct => Some(DirectInfo::of(&root).await?),
            ConversationKind::Channel | ConversationKind::Thread => None,
        };

        Ok(Self {
            id: conversation.id,
            root_id: conversation.root_id(),
            kind: conversation.kind,
            direct,
            thread_parent_message_id: conversation.parent_message_id,
        })
    }
}

impl DirectInfo {
    pub async fn of(direct: &Channel) -> laravel::Result<Self> {
        let members = ChannelParticipant::query()
            .with(ChannelParticipant::member.with(Member::user))
            .filter(ChannelParticipant::channel_id.eq(direct.id))
            .order_by(ChannelParticipant::member_id)
            .get()
            .await?
            .into_iter()
            .map(|participant| DirectMember {
                id: participant.member.id,
                name: participant.member.user.name.clone(),
                removed: participant.member.removed_at.is_some(),
            })
            .collect();
        let agent = match direct.direct_agent_id {
            Some(id) => {
                let agent = Agent::query()
                    .with(Agent::device_grant.with(DeviceGrant::device.with(Device::user)))
                    .filter(Agent::id.eq(id))
                    .first_or_fail()
                    .await?;
                let device = agent.device_grant.as_ref().map(|grant| &grant.device);

                Some(DirectAgent {
                    id: agent.id,
                    kit: agent.kit(),
                    paused: agent.is_paused(),
                    device_name: device.map(|device| device.name.clone()),
                    owner_name: device.map(|device| device.user.name.clone()),
                    name: agent.name.clone(),
                })
            }
            None => None,
        };

        Ok(Self { members, agent })
    }
}

/// The name of a conversation for the person who reads it. A viewer outside a `DirectMessage` learns only its kind.
/// A `Thread` takes the name of its root, plus ` · Thread`.
pub fn conversation_label(
    conversation: &Channel,
    root: &Channel,
    viewer_member_id: i64,
    direct: Option<&DirectInfo>,
) -> String {
    let mut label = match (root.kind, direct) {
        (ConversationKind::Direct, Some(direct)) => direct_label(direct, viewer_member_id),
        _ => format!("#{}", root.name),
    };
    if conversation.is_task_thread() {
        label.push_str(" · Task");
    } else if conversation.kind == ConversationKind::Thread {
        label.push_str(" · Thread");
    }

    label
}

fn direct_label(direct: &DirectInfo, viewer_member_id: i64) -> String {
    if !direct.members.iter().any(|member| member.id == viewer_member_id) {
        return "DirectMessage".to_owned();
    }
    match &direct.agent {
        Some(agent) => format!("DirectMessage com @{}", agent.name),
        None => match direct.members.iter().find(|member| member.id != viewer_member_id) {
            Some(other) => format!("DirectMessage com {}", other.name),
            None => "DirectMessage".to_owned(),
        },
    }
}

/// The name of a conversation in the queue of an `Agent`. Whoever sees the queue participates in the conversation.
pub fn queue_label(conversation: &Channel, root: &Channel) -> String {
    let name = match root.kind {
        ConversationKind::Direct => "DirectMessage".to_owned(),
        ConversationKind::Channel | ConversationKind::Thread => format!("#{}", root.name),
    };

    match conversation.kind {
        ConversationKind::Thread if conversation.is_task_thread() => format!("Task em {name}"),
        ConversationKind::Thread => format!("Thread em {name}"),
        ConversationKind::Channel | ConversationKind::Direct => name,
    }
}

#[model]
pub struct ChannelParticipant {
    pub id: i64,
    pub channel_id: i64,
    pub member_id: i64,
    pub created_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub member: BelongsTo<Member>,
}

#[factory(Channel)]
pub struct ChannelFactory;

impl ChannelFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Channel> {
        create!(Channel {
            workspace: Workspace::factory(),
            name: fake.unique().slug(),
            visibility: ChannelVisibility::Public,
        })
    }

    pub fn private(self) -> Self {
        self.state(|channel, _| channel.visibility(ChannelVisibility::Private))
    }
}

/// "  Projeto Novo " → `projeto-novo`: trimmed, lowercase, without accents, spaces as `-`.
pub fn normalize_name(raw: &str) -> String {
    let unaccented: String = raw
        .trim()
        .to_lowercase()
        .nfd()
        .filter(|char| !is_combining_mark(*char))
        .collect();

    unaccented.split_whitespace().collect::<Vec<_>>().join("-")
}

/// 1–80 characters matching `^[a-z0-9]+(-[a-z0-9]+)*$`.
pub fn is_valid_name(name: &str) -> bool {
    name.len() <= 80
        && name.split('-').all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}
