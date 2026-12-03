use laravel::db;
use laravel::model::{create, update};
use laravel::str::Uuid;

use crate::actions::read_markers::unread_count;
use crate::events::{MessageCreated, ReadMarkerUpdated};
use crate::models::{Channel, ChannelParticipant, Member, Message, MessagePayload, User};

pub enum Published {
    Created(MessagePayload),
    Existing(MessagePayload),
}

#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("client_id já usado com outro conteúdo")]
    ClientIdConflict,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so `#[from]` can't derive this.
impl From<laravel::Error> for PublishError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn publish_message(
    member: &Member,
    channel: &Channel,
    body: &str,
    client_id: Uuid,
) -> Result<Published, PublishError> {
    let author = User::find_or_fail(member.user_id).await?.name;

    match attempt(member, channel, body, client_id, &author).await {
        // A concurrent request with the same `client_id` inserted first: read its `Message` now.
        Err(PublishError::Database(error)) if db::is_unique_violation(&error) => {
            attempt(member, channel, body, client_id, &author).await
        }
        result => result,
    }
}

async fn attempt(
    member: &Member,
    channel: &Channel,
    body: &str,
    client_id: Uuid,
    author: &str,
) -> Result<Published, PublishError> {
    let published = db::transaction(async |tx| {
        let mut channel = Channel::query()
            .filter(Channel::id.eq(channel.id))
            .lock_for_update()
            .first_or_fail()
            .await?;

        if let Some(message) = Message::query()
            .filter(Message::member_id.eq(member.id) & Message::client_id.eq(client_id))
            .first()
            .await?
        {
            let same = message.channel_id == channel.id && message.body == body;
            return Ok(same.then(|| Published::Existing(MessagePayload::new(&message, author))));
        }

        let sequence = channel.last_sequence + 1;
        update!(channel {
            last_sequence: sequence
        })
        .await?;
        let message = create!(Message {
            channel_id: channel.id,
            member_id: member.id,
            sequence,
            body,
            client_id,
        })
        .await?;
        let (member_id, channel_id, now) = (member.id, channel.id, laravel::now());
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

        let payload = MessagePayload::new(&message, author);
        let created = MessageCreated {
            workspace_id: channel.workspace_id,
            payload: payload.clone(),
            recipient_user_ids: recipient_user_ids(channel.id).await?,
        };
        let marker = ReadMarkerUpdated {
            workspace_id: channel.workspace_id,
            user_id: member.user_id,
            channel_id,
            sequence: Some(sequence),
            message_id: Some(message.id),
            unread_count: unread_count(member_id, channel_id).await?,
        };
        tx.after_commit(|| async move {
            created.dispatch().await?;
            marker.dispatch().await
        })
        .await?;

        Ok(Some(Published::Created(payload)))
    })
    .await?;

    published.ok_or(PublishError::ClientIdConflict)
}

async fn recipient_user_ids(channel_id: i64) -> laravel::Result<Vec<i64>> {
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
