use laravel::db::{self, AnyTransaction, Json};
use laravel::model::{create, update};
use laravel::str::Uuid;

use crate::actions::attachments;
use crate::actions::interactive_plans::PlanError;
use crate::actions::mentions::{self, mentioned_names};
use crate::actions::message_pushes::schedule_pushes;
use crate::actions::read_markers::unread_count;
use crate::actions::runs::{dispatch, enqueue, publish_run};
use crate::actions::tasks;
use crate::actions::threads::{available_agents, find_or_create, summary, thread_agent_ids};
use crate::events::{MessageCreated, ReadMarkerUpdated, ThreadUpdated};
use crate::models::{
    Agent, AgentChannelParticipant, Attachment, Author, BlockedMention, Channel, ChannelParticipant, ConversationKind,
    ConversationRef, Locale, Member, Message, MessagePayload, Notice, Run, RunStatus, User,
};

/// How many `Run`s `Agent`s may fire in a conversation, one after the other, before a `Member` speaks again.
const AGENT_CHAIN_LIMIT: i32 = 10;

pub enum Published {
    Created(MessagePayload),
    Existing(MessagePayload),
}

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("client_id já usado com outro conteúdo")]
    ClientIdConflict,
    #[error("{0}")]
    DirectClosed(String),
    #[error("Um anexo não existe, não é seu ou já foi enviado.")]
    InvalidAttachments,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so `#[from]` can't derive this.
impl From<laravel::Error> for PublishError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// Where a `Message` goes: a conversation, or a reply to a root `Message`, whose `Thread` the first reply creates.
#[derive(Clone, Copy)]
pub enum PublishTarget<'a> {
    Conversation(&'a Channel),
    Reply { root: &'a Channel, parent: &'a Message },
}

pub async fn publish_message(
    member: &Member,
    target: PublishTarget<'_>,
    body: &str,
    client_id: Uuid,
) -> Result<Published, PublishError> {
    publish_with_attachments(member, target, body, client_id, &[]).await
}

/// `attachment_ids` are uploads of `member` that no `Message` has taken, at most [`attachments::MAX_PER_MESSAGE`].
pub async fn publish_with_attachments(
    member: &Member,
    target: PublishTarget<'_>,
    body: &str,
    client_id: Uuid,
    attachment_ids: &[i64],
) -> Result<Published, PublishError> {
    let author = Author::member(member, &User::find_or_fail(member.user_id).await?.name);

    let (published, devices) = match attempt(member, target, body, client_id, attachment_ids, &author).await {
        // A concurrent request with the same `client_id` inserted first: read its `Message` now.
        Err(PublishError::Database(error)) if db::is_unique_violation(&error) => {
            attempt(member, target, body, client_id, attachment_ids, &author).await
        }
        result => result,
    }?;
    // The `Message` is committed: a `Device` that can't be dispatched now starts its `Run` on the next dispatch.
    for device_id in devices {
        if let Err(error) = dispatch(device_id).await {
            tracing::error!(%error, device_id, "couldn't dispatch the Runs of the Device");
        }
    }

    Ok(published)
}

async fn attempt(
    member: &Member,
    target: PublishTarget<'_>,
    body: &str,
    client_id: Uuid,
    attachment_ids: &[i64],
    author: &Author,
) -> Result<(Published, Vec<i64>), PublishError> {
    db::transaction(async |tx| {
        // The root first, then the `Thread`: `remove_agent` locks the root, so it waits for a reply in flight.
        let (root, parent) = match target {
            PublishTarget::Conversation(conversation) => (lock(conversation.root_id()).await?, None),
            PublishTarget::Reply { root, parent } => (lock(root.id).await?, Some(parent)),
        };
        let mut conversation = match (target, parent) {
            (PublishTarget::Conversation(conversation), _) if conversation.id == root.id => Some(root.clone()),
            (PublishTarget::Conversation(conversation), _) => Some(lock(conversation.id).await?),
            (PublishTarget::Reply { .. }, Some(parent)) => {
                Channel::query()
                    .filter(Channel::parent_message_id.eq(parent.id))
                    .first()
                    .await?
            }
            (PublishTarget::Reply { .. }, None) => unreachable!("a reply always has a parent"),
        };

        if let Some(message) = Message::query()
            .filter(Message::member_id.eq(member.id) & Message::client_id.eq(client_id))
            .first()
            .await?
        {
            let same = message.body == body && conversation.as_ref().is_some_and(|c| c.id == message.channel_id);
            return Ok(match (same, conversation) {
                (true, Some(conversation)) => {
                    let reference = ConversationRef::of(&conversation).await?;
                    let mut payload = MessagePayload::new(&message, author.clone(), None, None, 0, reference);
                    payload.attachments = Attachment::payloads_of(&[message.id])
                        .await?
                        .remove(&message.id)
                        .unwrap_or_default();
                    Ok((Published::Existing(payload), Vec::new()))
                }
                _ => Err(PublishError::ClientIdConflict),
            });
        }

        let mut conversation = match (conversation.take(), parent) {
            (Some(conversation), None) => conversation,
            (_, Some(parent)) => {
                let thread = find_or_create(tx, &root, parent).await?;
                lock(thread.id).await?
            }
            (None, None) => unreachable!("a conversation target has a conversation"),
        };
        let reference = ConversationRef::of(&conversation).await?;

        let closed_by = reference
            .direct
            .iter()
            .flat_map(|direct| &direct.members)
            .find(|other| other.removed);
        if let Some(removed) = closed_by {
            return Ok(Err(PublishError::DirectClosed(format!(
                "{} não faz mais parte do Workspace",
                removed.name
            ))));
        }

        let Some(claimed) = attachments::claim(member, attachment_ids).await? else {
            return Ok(Err(PublishError::InvalidAttachments));
        };
        let written = Written {
            member,
            author,
            body,
            client_id,
            decision_node_id: None,
            for_plan: false,
        };
        let (payload, devices) = record_member_message(tx, &root, &mut conversation, written, claimed).await?;

        Ok(Ok((Published::Created(payload), devices)))
    })
    .await?
}

/// A `Message` of `member` in the `Thread` of a `Task` that changes its `Quadro`, in one transaction with the locks of
/// [`attempt`]. `change` returns the text of the `Message`; it checks everything before its first write, because its
/// refusal still commits. The `Message` queues a `Run` only for the `Agent` of the `Column`: a name in an answer is text.
pub(crate) async fn publish_plan_message(
    member: &Member,
    thread: &Channel,
    decision_node_id: Option<i64>,
    change: impl AsyncFnOnce(&mut AnyTransaction<'_>) -> laravel::Result<Result<String, PlanError>>,
) -> laravel::Result<Result<(), PlanError>> {
    let author = Author::member(member, &User::find_or_fail(member.user_id).await?.name);
    let published = db::transaction(async |tx| {
        let root = lock(thread.root_id()).await?;
        let mut conversation = lock(thread.id).await?;
        let body = match change(tx).await? {
            Ok(body) => body,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let written = Written {
            member,
            author: &author,
            body: &body,
            client_id: laravel::str::uuid(),
            decision_node_id,
            for_plan: true,
        };
        let (_, devices) = record_member_message(tx, &root, &mut conversation, written, Vec::new()).await?;

        Ok(Ok(devices))
    })
    .await?;
    let devices = match published {
        Ok(devices) => devices,
        Err(refusal) => return Ok(Err(refusal)),
    };
    for device_id in devices {
        if let Err(error) = dispatch(device_id).await {
            tracing::error!(%error, device_id, "couldn't dispatch the Runs of the Device");
        }
    }

    Ok(Ok(()))
}

/// What a `Member` writes in a conversation.
struct Written<'a> {
    member: &'a Member,
    author: &'a Author,
    body: &'a str,
    client_id: Uuid,
    decision_node_id: Option<i64>,
    /// A change of the `Quadro`: it goes to the `Agent` of the `Column`, whatever names its text has.
    for_plan: bool,
}

/// Saves the `Message` of a `Member` in `conversation`, which the caller holds locked after `root`, and queues the
/// `Run`s it asks for. Returns its payload and the `Device`s to dispatch after the commit.
async fn record_member_message(
    tx: &mut AnyTransaction<'_>,
    root: &Channel,
    conversation: &mut Channel,
    written: Written<'_>,
    mut claimed: Vec<Attachment>,
) -> laravel::Result<(MessagePayload, Vec<i64>)> {
    let Written {
        member,
        author,
        body,
        client_id,
        ..
    } = written;
    let reference = ConversationRef::of(conversation).await?;
    let sequence = conversation.last_sequence + 1;
    update!(conversation {
        last_sequence: sequence,
        agent_chain: 0
    })
    .await?;
    let mut message = create!(Message {
        channel_id: conversation.id,
        member_id: member.id,
        sequence,
        body,
        client_id,
        decision_node_id: written.decision_node_id,
    })
    .await?;
    mentions::record(message.id, body).await?;
    attachments::link(&mut message, &mut claimed).await?;
    schedule_pushes(&message).await?;
    let (member_id, channel_id, now) = (member.id, conversation.id, laravel::now());
    db::query!(
        tx,
        "INSERT INTO read_markers (member_id, channel_id, last_read_sequence, updated_at)
         VALUES ({member_id}, {channel_id}, {sequence}, {now})
         ON CONFLICT (member_id, channel_id) DO UPDATE SET
             last_read_sequence = greatest(read_markers.last_read_sequence, excluded.last_read_sequence),
             updated_at = excluded.updated_at"
    )
    .insert()
    .await?;

    let mut payload = MessagePayload::new(&message, author.clone(), None, None, 0, reference);
    payload.attachments = claimed.iter().map(Attachment::payload).collect();
    let recipient_user_ids = recipient_user_ids(conversation.id).await?;
    let created = MessageCreated {
        workspace_id: conversation.workspace_id,
        payload: payload.clone(),
        recipient_user_ids: recipient_user_ids.clone(),
    };
    let updated = match conversation.parent_message_id {
        Some(_) => Some(ThreadUpdated {
            workspace_id: conversation.workspace_id,
            payload: summary(conversation).await?,
            recipient_user_ids,
        }),
        None => None,
    };
    // A word of a person in the `Thread` of a `Task` is an action: the `Handoff` count starts again.
    tasks::acted(conversation).await?;
    let marker = ReadMarkerUpdated {
        workspace_id: conversation.workspace_id,
        user_id: member.user_id,
        channel_id,
        kind: conversation.kind,
        sequence: Some(sequence),
        message_id: Some(message.id),
        unread_count: unread_count(member_id, channel_id).await?,
    };
    tx.after_commit(|| async move {
        created.dispatch().await?;
        if let Some(updated) = updated {
            updated.dispatch().await?;
        }
        marker.dispatch().await
    })
    .await?;

    let devices = enqueue_triggers(tx, &message, root, conversation, written.for_plan).await?;

    Ok((payload, devices))
}

/// Why a `post_message` posted nothing.
pub(crate) enum AgentPostRefused {
    /// The `Run` ended or the `Agent` left the conversation meanwhile.
    Gone,
    /// An upload is missing, is not of the `Agent`, or already has a `Message`.
    InvalidAttachments,
}

/// A `Message` that an `Agent` posts with `post_message`. It does not reset the chain, and its mentions count in it.
/// `attachment_ids` are uploads of the `Agent` that no `Message` has taken, at most [`attachments::MAX_PER_MESSAGE`].
pub(crate) async fn publish_from_agent(
    run_id: i64,
    target: PublishTarget<'_>,
    body: &str,
    attachment_ids: &[i64],
) -> laravel::Result<Result<i64, AgentPostRefused>> {
    let published = db::transaction(async |tx| {
        // Here `Conversation` is a root or the `Thread` of a `Task`.
        let (root, parent) = match target {
            PublishTarget::Conversation(conversation) => (lock(conversation.root_id()).await?, None),
            PublishTarget::Reply { root, parent } => (lock(root.id).await?, Some(parent)),
        };
        let mut conversation = match (target, parent) {
            (_, Some(parent)) => {
                let thread = find_or_create(tx, &root, parent).await?;
                lock(thread.id).await?
            }
            (PublishTarget::Conversation(own), None) if own.id != root.id => lock(own.id).await?,
            _ => root.clone(),
        };
        // The order of `lock_chain`: the conversations, then the `Agent`s by id, then the `Run`.
        let mentioned = mentioned_in(&root, body).await?;
        lock_agents(mentioned.iter().map(|agent| agent.id).collect()).await?;
        let mut run = Run::query()
            .filter(Run::id.eq(run_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let present = root.direct_agent_id == Some(run.agent_id)
            || AgentChannelParticipant::query()
                .filter(
                    AgentChannelParticipant::channel_id.eq(root.id)
                        & AgentChannelParticipant::agent_id.eq(run.agent_id),
                )
                .exists()
                .await?;
        if run.status != RunStatus::Running || run.stopping || !present {
            return Ok(Err(AgentPostRefused::Gone));
        }

        let agent = Agent::find_or_fail(run.agent_id).await?;
        let Some(mut claimed) = attachments::claim_for_agent(&agent, attachment_ids).await? else {
            return Ok(Err(AgentPostRefused::InvalidAttachments));
        };
        let sequence = conversation.last_sequence + 1;
        update!(conversation {
            last_sequence: sequence
        })
        .await?;
        let mut message = create!(Message {
            channel_id: conversation.id,
            agent_id: agent.id,
            sequence,
            body,
        })
        .await?;
        mentions::record(message.id, body).await?;
        attachments::link(&mut message, &mut claimed).await?;
        schedule_pushes(&message).await?;

        let reference = ConversationRef::of(&conversation).await?;
        let mut payload = MessagePayload::new(&message, Author::agent(&agent), None, Some(Vec::new()), 0, reference);
        payload.attachments = claimed.iter().map(Attachment::payload).collect();
        let recipient_user_ids = recipient_user_ids(conversation.id).await?;
        let created = MessageCreated {
            workspace_id: conversation.workspace_id,
            payload,
            recipient_user_ids: recipient_user_ids.clone(),
        };
        let updated = match conversation.parent_message_id {
            Some(_) => Some(ThreadUpdated {
                workspace_id: conversation.workspace_id,
                payload: summary(&conversation).await?,
                recipient_user_ids,
            }),
            None => None,
        };
        tx.after_commit(|| async move {
            created.dispatch().await?;
            if let Some(updated) = updated {
                updated.dispatch().await?;
            }
            Ok(())
        })
        .await?;

        let blocked = run.blocked_mentions.0.len();
        let devices = trigger_from_agent(tx, &mut conversation, &message, &mut run).await?;
        if run.blocked_mentions.0.len() != blocked {
            publish_run(&agent, &run).await?;
        }

        Ok(Ok((message.id, devices)))
    })
    .await?;

    let (message_id, devices) = match published {
        Ok(published) => published,
        Err(refused) => return Ok(Err(refused)),
    };
    for device_id in devices {
        if let Err(error) = dispatch(device_id).await {
            tracing::error!(%error, device_id, "couldn't dispatch the Runs of the Device");
        }
    }

    Ok(Ok(message_id))
}

/// A `Message` of the system in `conversation`, which the caller holds locked: no author, and nothing triggers from it.
pub(crate) async fn notice(conversation: &mut Channel, notice: &Notice) -> laravel::Result<()> {
    let sequence = conversation.last_sequence + 1;
    update!(conversation {
        last_sequence: sequence
    })
    .await?;
    let message = create!(Message {
        channel_id: conversation.id,
        sequence,
        body: notice.text(Locale::PtBr),
        notice: Json(notice.clone()),
    })
    .await?;

    let recipient_user_ids = recipient_user_ids(conversation.id).await?;
    MessageCreated {
        workspace_id: conversation.workspace_id,
        payload: MessagePayload::new(
            &message,
            Author::System,
            None,
            None,
            0,
            ConversationRef::of(conversation).await?,
        ),
        recipient_user_ids: recipient_user_ids.clone(),
    }
    .dispatch()
    .await?;
    if conversation.parent_message_id.is_some() {
        ThreadUpdated {
            workspace_id: conversation.workspace_id,
            payload: summary(conversation).await?,
            recipient_user_ids,
        }
        .dispatch()
        .await?;
    }

    Ok(())
}

pub(crate) async fn lock(id: i64) -> laravel::Result<Channel> {
    Channel::query()
        .filter(Channel::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}

/// Queues the `Run`s that `message` asks for. Returns the `Device`s to dispatch once, in the order they appear.
/// - `Channel`: one `Run` for each mentioned `Agent` that is active in it, in the order of the mentions.
/// - `DirectMessage` with an `Agent`, and its `Thread`s: one `Run` for that `Agent`, and no mention is read.
/// - `Thread` of a `Channel`: the mentioned `Agent`s as above; without one, the only `Agent` of the `Thread`, if any.
async fn enqueue_triggers(
    tx: &mut db::AnyTransaction<'_>,
    message: &Message,
    root: &Channel,
    conversation: &mut Channel,
    for_plan: bool,
) -> laravel::Result<Vec<i64>> {
    match (root.kind, root.direct_agent_id) {
        (ConversationKind::Direct, Some(agent_id)) => {
            let agent = Agent::find_or_fail(agent_id).await?;

            Ok(enqueue(tx, message, &agent, conversation, None)
                .await?
                .into_iter()
                .collect())
        }
        (ConversationKind::Direct, None) => Ok(Vec::new()),
        _ => {
            let available = available_agents(root.id).await?;
            let mut chosen: Vec<&Agent> = match for_plan {
                true => Vec::new(),
                false => mentioned_names(&message.body)
                    .iter()
                    .filter_map(|name| available.iter().find(|agent| agent.name == *name))
                    .collect(),
            };
            if chosen.is_empty()
                && !for_plan
                && let Some(parent_id) = conversation.parent_message_id
            {
                let parent = Message::find_or_fail(parent_id).await?;
                if let [only] = thread_agent_ids(root, &parent, Some(conversation)).await?[..] {
                    chosen.extend(available.iter().find(|agent| agent.id == only));
                }
            }
            // In the `Thread` of a `Task`, a `Message` without a mention goes to the `Agent` of the `Column`.
            let column_agent = match chosen.is_empty() {
                true => tasks::column_agent(root, conversation).await?,
                false => None,
            };
            chosen.extend(column_agent.as_ref());
            // `enqueue` locks each `Agent` in the order of the mentions: lock them by id first, or two conversations deadlock.
            lock_agents(chosen.iter().map(|agent| agent.id).collect()).await?;

            let mut devices = Vec::new();
            for agent in chosen {
                if let Some(device_id) = enqueue(tx, message, agent, conversation, None).await?
                    && !devices.contains(&device_id)
                {
                    devices.push(device_id);
                }
            }

            Ok(devices)
        }
    }
}

/// The active `Agent`s of `root` that `text` mentions, in the order of the mentions.
async fn mentioned_in(root: &Channel, text: &str) -> laravel::Result<Vec<Agent>> {
    let available = match (root.kind, root.direct_agent_id) {
        (ConversationKind::Direct, Some(agent_id)) => Some(Agent::find_or_fail(agent_id).await?)
            .filter(|agent| !agent.is_paused() && !agent.is_archived())
            .into_iter()
            .collect(),
        (ConversationKind::Direct, None) => Vec::new(),
        _ => available_agents(root.id).await?,
    };

    Ok(mentioned_names(text)
        .iter()
        .filter_map(|name| available.iter().find(|agent| agent.name == *name).cloned())
        .collect())
}

/// Locks what `trigger_from_agent` writes, before the `Run` lock: the root, the `Thread` and the mentioned `Agent`s by id.
/// The `Run` leaves its conversation fixed, so it is read without a lock.
pub(crate) async fn lock_chain(run: &Run, text: &str) -> laravel::Result<()> {
    let conversation = Channel::find_or_fail(run.channel_id).await?;
    let root = lock(conversation.root_id()).await?;
    if conversation.id != root.id {
        lock(conversation.id).await?;
    }

    let mut agent_ids: Vec<i64> = mentioned_in(&root, text)
        .await?
        .iter()
        .map(|agent| agent.id)
        .filter(|id| *id != run.agent_id)
        .collect();
    // A `Handoff` queues the `Run` of another `Column`.
    agent_ids.extend(tasks::column_agent_ids(&conversation).await?);

    lock_agents(agent_ids).await
}

/// Locks the `Agent`s by id, the order every path that locks several of them follows.
async fn lock_agents(agent_ids: Vec<i64>) -> laravel::Result<()> {
    if !agent_ids.is_empty() {
        Agent::query()
            .filter(Agent::id.is_in(&agent_ids))
            .order_by(Agent::id)
            .lock_for_update()
            .get()
            .await?;
    }

    Ok(())
}

/// Queues the `Run`s that the final text of an `Agent` asks for, up to the chain limit of the conversation. A mention past
/// the limit goes to `run.blocked_mentions`. The caller holds the locks of `lock_chain` and sends the returned `Device`s
/// to dispatch after the commit.
pub(crate) async fn trigger_from_agent(
    tx: &mut db::AnyTransaction<'_>,
    conversation: &mut Channel,
    message: &Message,
    run: &mut Run,
) -> laravel::Result<Vec<i64>> {
    let root = Channel::find_or_fail(conversation.root_id()).await?;
    let (mut chain, mut blocked, mut devices) = (conversation.agent_chain, run.blocked_mentions.0.clone(), Vec::new());

    let mentioned = mentioned_in(&root, &message.body).await?;
    // A conversation counts its own chain; the cascade counts across the conversations that `post_message` reaches.
    let cascade = run.cascade_id.unwrap_or(run.id);
    let mut spawned = 0;
    if !mentioned.is_empty() {
        // The lock makes the `Run`s of one cascade that finish together count one after the other.
        Run::query()
            .filter(Run::id.eq(cascade))
            .lock_for_update()
            .first()
            .await?;
        spawned = Run::query().filter(Run::cascade_id.eq(cascade)).count().await?;
    }

    for agent in mentioned {
        if agent.id == run.agent_id {
            continue;
        }
        if chain >= AGENT_CHAIN_LIMIT || spawned >= AGENT_CHAIN_LIMIT as u64 {
            blocked.push(BlockedMention {
                agent_id: agent.id,
                name: agent.name,
            });
            continue;
        }

        chain += 1;
        if let Some(device_id) = enqueue(tx, message, &agent, conversation, Some(&*run)).await? {
            spawned += 1;
            if !devices.contains(&device_id) {
                devices.push(device_id);
            }
        }
    }

    if chain != conversation.agent_chain {
        update!(conversation { agent_chain: chain }).await?;
    }
    if blocked != run.blocked_mentions.0 {
        update!(run {
            blocked_mentions: Json(blocked)
        })
        .await?;
    }

    Ok(devices)
}

/// The users who read the conversation: the participants of its root, for a `Thread` too.
pub(crate) async fn recipient_user_ids(channel_id: i64) -> laravel::Result<Vec<i64>> {
    let channel_id = db::query!("SELECT coalesce(root_channel_id, id) FROM channels WHERE id = {channel_id}")
        .scalar::<i64>()
        .await?
        .unwrap_or(channel_id);
    let participants = ChannelParticipant::query()
        .with(ChannelParticipant::member)
        .filter(ChannelParticipant::channel_id.eq(channel_id))
        .get()
        .await?;

    Ok(participants
        .iter()
        .filter(|participant| participant.member.removed_at.is_none())
        .map(|participant| participant.member.user_id)
        .collect())
}
