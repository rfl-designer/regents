use std::collections::HashMap;

use laravel::model::{BelongsTo, Faker, HasOne, IntoCreate, Relation as _, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::models::{
    Agent, ApprovalContext, ApprovalPayload, ApprovalRequest, ApprovalState, Channel, ConversationRef, Kit, Member,
    ProjectedPart, Run, RunPayload,
};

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
    /// The `ApprovalRequest`s of the `Run`, only in a `Message` of an `Agent`.
    pub approvals: Option<Vec<ApprovalPayload>>,
    pub conversation: ConversationRef,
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
    pub fn new(
        message: &Message,
        author: Author,
        run: Option<&Run>,
        approvals: Option<Vec<ApprovalPayload>>,
        pending_approvals: i64,
        conversation: ConversationRef,
    ) -> Self {
        Self {
            id: message.id,
            channel_id: message.channel_id,
            sequence: message.sequence,
            author,
            body: message.body.clone(),
            client_id: message.client_id,
            created_at: message.created_at,
            run: run.map(|run| RunPayload::new(run, pending_approvals)),
            parts: run.map(|run| run.parts.0.clone()),
            last_event_sequence: run.map(|run| run.last_event_sequence),
            approvals,
            conversation,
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
    /// The `ApprovalRequest`s are the ones `viewer` sees, who participates in the `Channel`.
    pub async fn before(conversation: &Channel, before: Option<i64>, viewer: &Member) -> laravel::Result<Self> {
        let channel_id = conversation.id;
        let reference = ConversationRef::of(conversation).await?;
        let mut messages = Message::query()
            .with((Message::member.with(Member::user), Message::agent, Message::run))
            .filter(Message::channel_id.eq(channel_id) & Message::sequence.lt(before.unwrap_or(i64::MAX)))
            .order_by(Message::sequence.desc())
            .limit(PAGE_SIZE + 1)
            .get()
            .await?;
        let has_older = messages.len() as u64 > PAGE_SIZE;
        messages.truncate(PAGE_SIZE as usize);

        let mut approvals = approvals_of(&messages, viewer).await?;

        Ok(Self {
            messages: messages
                .iter()
                .rev()
                .map(|message| loaded_payload(message, approvals.remove(&message.id), reference.clone()))
                .collect(),
            has_older,
        })
    }
}

/// The `ApprovalRequest`s of the `Run`s of `messages`, by `Message` id and in order of creation.
async fn approvals_of(messages: &[Message], viewer: &Member) -> laravel::Result<HashMap<i64, Vec<ApprovalPayload>>> {
    let runs: Vec<&Run> = messages.iter().filter_map(|message| message.run.as_ref()).collect();
    let run_ids: Vec<i64> = runs.iter().map(|run| run.id).collect();
    let requests = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.is_in(&run_ids))
        .order_by(ApprovalRequest::id)
        .get()
        .await?;

    let mut by_message: HashMap<i64, Vec<ApprovalPayload>> = HashMap::new();
    for run in runs
        .into_iter()
        .filter(|run| requests.iter().any(|request| request.run_id == run.id))
    {
        let context = ApprovalContext::of_run(run).await?;
        let payloads = requests
            .iter()
            .filter(|request| request.run_id == run.id)
            .map(|request| ApprovalPayload::for_viewer(request, &context, viewer.user_id, true))
            .collect();
        by_message.insert(run.message_id, payloads);
    }

    Ok(by_message)
}

/// The payload of a `Message` whose `member` (with its `user`), `agent` and `run` are loaded.
fn loaded_payload(
    message: &Message,
    approvals: Option<Vec<ApprovalPayload>>,
    conversation: ConversationRef,
) -> MessagePayload {
    let author = match (message.member.as_ref(), message.agent.as_ref()) {
        (Some(member), _) => Author::member(member, &member.user.name),
        (None, Some(agent)) => Author::agent(agent),
        (None, None) => unreachable!("messages_one_author gives every message an author"),
    };

    let approvals = message.agent.as_ref().map(|_| approvals.unwrap_or_default());
    let pending = approvals
        .iter()
        .flatten()
        .filter(|approval| approval.state == ApprovalState::Pending)
        .count() as i64;

    MessagePayload::new(message, author, message.run.as_ref(), approvals, pending, conversation)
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
