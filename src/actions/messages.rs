use laravel::db;
use laravel::model::{create, update};
use laravel::str::Uuid;

use crate::actions::mentions::mentioned_names;
use crate::actions::read_markers::unread_count;
use crate::actions::runs::{dispatch, enqueue};
use crate::actions::threads::{available_agents, find_or_create, summary, thread_agent_ids};
use crate::events::{MessageCreated, ReadMarkerUpdated, ThreadUpdated};
use crate::models::{
    Agent, Author, Channel, ChannelParticipant, ConversationKind, ConversationRef, Member, Message, MessagePayload,
    User,
};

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
    let author = Author::member(member, &User::find_or_fail(member.user_id).await?.name);

    let (published, devices) = match attempt(member, target, body, client_id, &author).await {
        // A concurrent request with the same `client_id` inserted first: read its `Message` now.
        Err(PublishError::Database(error)) if db::is_unique_violation(&error) => {
            attempt(member, target, body, client_id, &author).await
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
                    let payload = MessagePayload::new(&message, author.clone(), None, None, 0, reference);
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

        let sequence = conversation.last_sequence + 1;
        update!(conversation {
            last_sequence: sequence
        })
        .await?;
        let message = create!(Message {
            channel_id: conversation.id,
            member_id: member.id,
            sequence,
            body,
            client_id,
        })
        .await?;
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

        let payload = MessagePayload::new(&message, author.clone(), None, None, 0, reference);
        let recipient_user_ids = recipient_user_ids(conversation.id).await?;
        let created = MessageCreated {
            workspace_id: conversation.workspace_id,
            payload: payload.clone(),
            recipient_user_ids: recipient_user_ids.clone(),
        };
        let updated = match conversation.kind {
            ConversationKind::Thread => Some(ThreadUpdated {
                workspace_id: conversation.workspace_id,
                payload: summary(&conversation).await?,
                recipient_user_ids,
            }),
            ConversationKind::Channel | ConversationKind::Direct => None,
        };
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

        let devices = enqueue_triggers(tx, &message, &root, &mut conversation).await?;

        Ok(Ok((Published::Created(payload), devices)))
    })
    .await?
}

async fn lock(id: i64) -> laravel::Result<Channel> {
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
) -> laravel::Result<Vec<i64>> {
    match (root.kind, root.direct_agent_id) {
        (ConversationKind::Direct, Some(agent_id)) => {
            let agent = Agent::find_or_fail(agent_id).await?;

            Ok(enqueue(tx, message, &agent, conversation).await?.into_iter().collect())
        }
        (ConversationKind::Direct, None) => Ok(Vec::new()),
        _ => {
            let available = available_agents(root.id).await?;
            let mut chosen: Vec<&Agent> = mentioned_names(&message.body)
                .iter()
                .filter_map(|name| available.iter().find(|agent| agent.name == *name))
                .collect();
            if chosen.is_empty()
                && let Some(parent_id) = conversation.parent_message_id
            {
                let parent = Message::find_or_fail(parent_id).await?;
                if let [only] = thread_agent_ids(root, &parent, Some(conversation)).await?[..] {
                    chosen.extend(available.iter().find(|agent| agent.id == only));
                }
            }

            let mut devices = Vec::new();
            for agent in chosen {
                if let Some(device_id) = enqueue(tx, message, agent, conversation).await?
                    && !devices.contains(&device_id)
                {
                    devices.push(device_id);
                }
            }

            Ok(devices)
        }
    }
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
