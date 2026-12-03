use laravel::model::{BelongsTo, Faker, IntoCreate, Relation as _, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{Channel, Member};

const PAGE_SIZE: u64 = 50;

#[model]
pub struct Message {
    pub id: i64,
    pub channel_id: i64,
    pub member_id: i64,
    pub sequence: i64,
    pub body: String,
    pub client_id: Uuid,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub member: BelongsTo<Member>,
}

#[derive(Clone, Debug, Serialize)]
pub struct MessagePayload {
    pub id: i64,
    pub channel_id: i64,
    pub sequence: i64,
    pub author: Author,
    pub body: String,
    pub client_id: Uuid,
    pub created_at: Timestamp,
}

#[derive(Clone, Debug, Serialize)]
pub struct Author {
    pub member_id: i64,
    pub name: String,
}

impl MessagePayload {
    pub fn new(message: &Message, author_name: &str) -> Self {
        Self {
            id: message.id,
            channel_id: message.channel_id,
            sequence: message.sequence,
            author: Author {
                member_id: message.member_id,
                name: author_name.to_owned(),
            },
            body: message.body.clone(),
            client_id: message.client_id,
            created_at: message.created_at,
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
            .with(Message::member.with(Member::user))
            .filter(Message::channel_id.eq(channel_id) & Message::sequence.lt(before.unwrap_or(i64::MAX)))
            .order_by(Message::sequence.desc())
            .limit(PAGE_SIZE + 1)
            .get()
            .await?;
        let has_older = messages.len() as u64 > PAGE_SIZE;
        messages.truncate(PAGE_SIZE as usize);

        Ok(Self {
            messages: messages
                .iter()
                .rev()
                .map(|message| MessagePayload::new(message, &message.member.user.name))
                .collect(),
            has_older,
        })
    }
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
