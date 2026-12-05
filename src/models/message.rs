use laravel::model::{BelongsTo, Faker, HasOne, IntoCreate, Relation as _, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Agent, Channel, Kit, Member, ProjectedPart, Run, RunPayload};

const PAGE_SIZE: u64 = 50;

#[model]
pub struct Message {
    pub id: i64,
    pub channel_id: i64,
    pub member_id: Option<i64>,
    pub agent_id: Option<i64>,
    pub sequence: i64,
    pub body: String,
    pub client_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub member: BelongsTo<Option<Member>>,
    #[belongs_to]
    pub agent: BelongsTo<Option<Agent>>,
    #[has_one]
    pub run: HasOne<Option<Run>>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MessagePayload {
    pub id: i64,
    pub channel_id: i64,
    pub sequence: i64,
    pub author: Author,
    pub body: String,
    pub client_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub run: Option<RunPayload>,
    /// The projection of the `Run`, only in a `Message` of an `Agent`.
    pub parts: Option<Vec<ProjectedPart>>,
    pub last_event_sequence: Option<i64>,
}

/// A `Message` has exactly one author: the database enforces it (`messages_one_author`).
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Author {
    Member { member_id: i64, name: String },
    Agent { agent_id: i64, name: String, kit: Kit },
}

impl Author {
    pub fn member(member: &Member, name: &str) -> Self {
        Self::Member {
            member_id: member.id,
            name: name.to_owned(),
        }
    }

    pub fn agent(agent: &Agent) -> Self {
        Self::Agent {
            agent_id: agent.id,
            name: agent.name.clone(),
            kit: agent.kit(),
        }
    }
}

impl MessagePayload {
    pub fn new(message: &Message, author: Author, run: Option<&Run>) -> Self {
        Self {
            id: message.id,
            channel_id: message.channel_id,
            sequence: message.sequence,
            author,
            body: message.body.clone(),
            client_id: message.client_id,
            created_at: message.created_at,
            run: run.map(RunPayload::new),
            parts: run.map(|run| run.parts.0.clone()),
            last_event_sequence: run.map(|run| run.last_event_sequence),
        }
    }
}

/// Up to [`PAGE_SIZE`] `Message`s of a `Channel` before a `sequence`, oldest first.
#[derive(Default, Serialize)]
pub struct MessagePage {
    pub messages: Vec<MessagePayload>,
    pub has_older: bool,
}

impl MessagePage {
    pub async fn before(channel_id: i64, before: Option<i64>) -> laravel::Result<Self> {
        let mut messages = Message::query()
            .with((Message::member.with(Member::user), Message::agent, Message::run))
            .filter(Message::channel_id.eq(channel_id) & Message::sequence.lt(before.unwrap_or(i64::MAX)))
            .order_by(Message::sequence.desc())
            .limit(PAGE_SIZE + 1)
            .get()
            .await?;
        let has_older = messages.len() as u64 > PAGE_SIZE;
        messages.truncate(PAGE_SIZE as usize);

        Ok(Self {
            messages: messages.iter().rev().map(loaded_payload).collect(),
            has_older,
        })
    }
}

/// The payload of a `Message` whose `member` (with its `user`), `agent` and `run` are loaded.
fn loaded_payload(message: &Message) -> MessagePayload {
    let author = match (message.member.as_ref(), message.agent.as_ref()) {
        (Some(member), _) => Author::member(member, &member.user.name),
        (None, Some(agent)) => Author::agent(agent),
        (None, None) => unreachable!("messages_one_author gives every message an author"),
    };

    MessagePayload::new(message, author, message.run.as_ref())
}

#[factory(Message)]
pub struct MessageFactory;

impl MessageFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Message> {
        create!(Message {
            channel: Channel::factory(),
            member: Member::factory(),
            sequence: 1,
            body: fake.sentence(),
            client_id: fake.uuid(),
        })
    }
}
