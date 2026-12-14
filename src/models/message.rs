use std::collections::HashMap;

use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, HasOne, IntoCreate, Relation as _, create, factory, model};
use laravel::str::Uuid;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::run_retries::retry_outlooks;
use crate::actions::threads::summaries;
use crate::models::{
    Agent, ApprovalContext, ApprovalPayload, ApprovalRequest, ApprovalState, Attachment, AttachmentPayload, Channel,
    ConversationKind, ConversationRef, Kit, Locale, Member, Notice, ProjectedPart, Routine, Run, RunPayload,
};
use crate::support::i18n::tr;

const PAGE_SIZE: u64 = 50;
/// The most `Message`s of the page that opens a search result: from the one found to the newest.
const AROUND_LIMIT: u64 = 300;
/// The `Message`s before the one found that its page also holds, for context.
const AROUND_LEAD: i64 = 5;

#[model]
pub struct Message {
    pub id: i64,
    pub channel_id: i64,
    pub member_id: Option<i64>,
    pub agent_id: Option<i64>,
    /// The `Routine` that wrote the instruction of a `Firing`.
    pub routine_id: Option<i64>,
    /// The name of that `Routine`, kept after it is deleted.
    pub routine_name: Option<String>,
    pub sequence: i64,
    pub body: String,
    /// The names of its `Attachment`s, for the search. `attachments::link` keeps it.
    #[default]
    pub file_names: String,
    pub client_id: Option<Uuid>,
    /// What Regents says in this `Message`, when it wrote the text: `body` keeps it in Portuguese.
    pub notice: Option<Json<Notice>>,
    /// When the author last changed the text. An `Agent` never has one.
    pub edited_at: Option<Timestamp>,
    /// When the `Message` was deleted: `body` and `file_names` are empty from then on.
    pub deleted_at: Option<Timestamp>,
    /// The `Member` who deleted it: the author, or an `Owner` or `Admin` moderating.
    pub deleted_by: Option<i64>,
    /// The node of a `Quadro` a `Dúvida`, or the answer to it, belongs to.
    pub decision_node_id: Option<i64>,
    /// When the `Agent` answered this `Dúvida`.
    pub doubt_answered_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub member: BelongsTo<Option<Member>>,
    #[belongs_to]
    pub agent: BelongsTo<Option<Agent>>,
    #[belongs_to]
    pub routine: BelongsTo<Option<Routine>>,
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
    /// What Regents says here, when it wrote the text: `body` is its reading in the language of the viewer.
    pub notice: Option<Notice>,
    pub attachments: Vec<AttachmentPayload>,
    pub client_id: Option<Uuid>,
    pub created_at: Timestamp,
    pub edited_at: Option<Timestamp>,
    /// With a value, the `Message` shows only "Mensagem apagada", with its author and this date.
    pub deleted_at: Option<Timestamp>,
    pub run: Option<RunPayload>,
    /// The projection of the `Run`, only in a `Message` of an `Agent`.
    pub parts: Option<Vec<ProjectedPart>>,
    pub last_event_sequence: Option<i64>,
    /// The `ApprovalRequest`s of the `Run`, only in a `Message` of an `Agent`.
    pub approvals: Option<Vec<ApprovalPayload>>,
    pub conversation: ConversationRef,
    /// The `Thread` of the `Message`, only in a root `Message` that has one.
    pub thread: Option<ThreadSummary>,
}

/// What the author's edit or a deletion changes in a `Message`: the stream and the response carry it, and the page
/// merges it into the `Message` it holds.
#[derive(Clone, Debug, Serialize)]
pub struct MessageChange {
    pub id: i64,
    pub channel_id: i64,
    pub body: String,
    pub edited_at: Option<Timestamp>,
    pub deleted_at: Option<Timestamp>,
    pub attachments: Vec<AttachmentPayload>,
}

impl MessageChange {
    pub fn of(message: &Message, attachments: Vec<AttachmentPayload>) -> Self {
        Self {
            id: message.id,
            channel_id: message.channel_id,
            body: message.body.clone(),
            edited_at: message.edited_at,
            deleted_at: message.deleted_at,
            attachments,
        }
    }
}

/// The `Thread` of a `Message` as the link under it shows it. `unread_count` is the viewer's: `None` without a
/// `ReadMarker` in the `Thread`, and always `None` in `thread.updated`, where the client keeps the value it has.
#[derive(Clone, Debug, Serialize)]
pub struct ThreadSummary {
    pub id: i64,
    pub parent_message_id: i64,
    pub reply_count: i64,
    pub last_reply_at: Timestamp,
    /// The authors of the 5 latest replies, each once, the latest first.
    pub authors: Vec<Author>,
    pub unread_count: Option<i64>,
}

/// A `Message` has at most one author: the database enforces it (`messages_at_most_one_author`). One with none is a
/// notice of the system. A `Routine` is the author of the root of its `Firing`.
#[derive(Clone, Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Author {
    Member {
        member_id: i64,
        name: String,
    },
    Agent {
        agent_id: i64,
        name: String,
        kit: Kit,
        archived: bool,
    },
    /// `routine_id` and `creator_name` are `None` once the `Routine` is deleted.
    Routine {
        routine_id: Option<i64>,
        name: String,
        creator_name: Option<String>,
    },
    System,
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
            archived: agent.is_archived(),
        }
    }

    /// "Routine · <name>", with the creator for the detail. `routine` has its `creator` and the creator's `user` loaded.
    pub fn routine(routine: &Routine) -> Self {
        Self::Routine {
            routine_id: Some(routine.id),
            name: routine.name.clone(),
            creator_name: Some(routine.creator.user.name.clone()),
        }
    }

    /// The author of a `Message` whose `member` (with its `user`), `agent` and `routine` (with its `creator` and the
    /// creator's `user`) are loaded.
    pub fn of(message: &Message) -> Self {
        match (
            message.member.as_ref(),
            message.agent.as_ref(),
            message.routine.as_ref(),
        ) {
            (Some(member), _, _) => Self::member(member, &member.user.name),
            (None, Some(agent), _) => Self::agent(agent),
            (None, None, Some(routine)) => Self::routine(routine),
            (None, None, None) => match &message.routine_name {
                Some(name) => Self::Routine {
                    routine_id: None,
                    name: name.clone(),
                    creator_name: None,
                },
                None => Self::System,
            },
        }
    }
}

impl MessagePayload {
    /// The payload as a reader of `locale` sees it: what Regents wrote is in their language.
    pub fn localized(mut self, locale: Locale) -> Self {
        if let Some(notice) = &self.notice
            && self.deleted_at.is_none()
        {
            self.body = notice.text(locale);
        }
        if let Some(run) = &mut self.run {
            run.error = run.error.take().map(|error| tr(locale, &error).into_owned());
        }

        self
    }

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
            notice: message.notice.as_ref().map(|notice| notice.0.clone()),
            attachments: Vec::new(),
            client_id: message.client_id,
            created_at: message.created_at,
            edited_at: message.edited_at,
            deleted_at: message.deleted_at,
            run: run.map(|run| RunPayload::new(run, pending_approvals)),
            parts: run.map(|run| run.parts.0.clone()),
            last_event_sequence: run.map(|run| run.last_event_sequence),
            approvals,
            conversation,
            thread: None,
        }
    }
}

impl MessagePayload {
    /// The `Message` `id` of `conversation` as `viewer` reads it, with its `Thread` link, for the drawer of a `Thread`.
    pub async fn find(
        conversation: &Channel,
        id: i64,
        viewer: &Member,
        locale: Locale,
    ) -> laravel::Result<Option<Self>> {
        let Some(message) = Message::query()
            .with((
                Message::member.with(Member::user),
                Message::agent,
                Message::run,
                Message::routine.with(Routine::creator.with(Member::user)),
            ))
            .filter(Message::id.eq(id) & Message::channel_id.eq(conversation.id))
            .first()
            .await?
        else {
            return Ok(None);
        };
        let mut approvals = approvals_of(std::slice::from_ref(&message), viewer).await?;
        let mut payload = loaded_payload(
            &message,
            approvals.remove(&message.id),
            ConversationRef::of(conversation).await?,
        );
        if let (Some(shown), Some(run)) = (payload.run.take(), message.run.as_ref()) {
            payload.run = Some(shown.with_retry(retry_outlooks(&[run]).await?.get(&run.id)));
        }
        payload.thread = summaries(&[message.id], viewer).await?.remove(&message.id);
        payload.attachments = Attachment::payloads_of(&[message.id])
            .await?
            .remove(&message.id)
            .unwrap_or_default();

        Ok(Some(payload.localized(locale)))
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
    pub async fn before(
        conversation: &Channel,
        before: Option<i64>,
        viewer: &Member,
        locale: Locale,
    ) -> laravel::Result<Self> {
        Self::load(conversation, before.unwrap_or(i64::MAX), 0, PAGE_SIZE, viewer, locale).await
    }

    /// The page that holds the `Message` of `sequence` with the ones after it up to the newest, so it has no gap with
    /// the stream. A `Message` more than [`AROUND_LIMIT`] back is not in it.
    pub async fn around(
        conversation: &Channel,
        sequence: i64,
        viewer: &Member,
        locale: Locale,
    ) -> laravel::Result<Self> {
        Self::load(
            conversation,
            i64::MAX,
            sequence - AROUND_LEAD,
            AROUND_LIMIT,
            viewer,
            locale,
        )
        .await
    }

    async fn load(
        conversation: &Channel,
        before: i64,
        from: i64,
        size: u64,
        viewer: &Member,
        locale: Locale,
    ) -> laravel::Result<Self> {
        let channel_id = conversation.id;
        let reference = ConversationRef::of(conversation).await?;
        let mut messages = Message::query()
            .with((
                Message::member.with(Member::user),
                Message::agent,
                Message::run,
                Message::routine.with(Routine::creator.with(Member::user)),
            ))
            .filter(Message::channel_id.eq(channel_id) & Message::sequence.lt(before) & Message::sequence.ge(from))
            .order_by(Message::sequence.desc())
            .limit(size + 1)
            .get()
            .await?;
        let has_older = messages.len() as u64 > size || from > 1;
        messages.truncate(size as usize);

        let mut approvals = approvals_of(&messages, viewer).await?;
        let parent_ids: Vec<i64> = messages.iter().map(|message| message.id).collect();
        let mut attachments = Attachment::payloads_of(&parent_ids).await?;
        let runs: Vec<&Run> = messages.iter().filter_map(|message| message.run.as_ref()).collect();
        let retries = retry_outlooks(&runs).await?;
        let mut threads = match conversation.kind {
            ConversationKind::Thread => HashMap::new(),
            ConversationKind::Channel | ConversationKind::Direct => summaries(&parent_ids, viewer).await?,
        };

        Ok(Self {
            messages: messages
                .iter()
                .rev()
                .map(|message| {
                    let mut payload = loaded_payload(message, approvals.remove(&message.id), reference.clone());
                    payload.run = payload.run.take().map(|run| {
                        let outlook = retries.get(&run.id);
                        run.with_retry(outlook)
                    });
                    payload.thread = threads.remove(&message.id);
                    payload.attachments = attachments.remove(&message.id).unwrap_or_default();
                    payload.localized(locale)
                })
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
            .map(|request| ApprovalPayload::for_viewer(request, &context, viewer.user_id, viewer.id, true))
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
    let approvals = message.agent.as_ref().map(|_| approvals.unwrap_or_default());
    let pending = approvals
        .iter()
        .flatten()
        .filter(|approval| approval.state == ApprovalState::Pending)
        .count() as i64;

    MessagePayload::new(
        message,
        Author::of(message),
        message.run.as_ref(),
        approvals,
        pending,
        conversation,
    )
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
