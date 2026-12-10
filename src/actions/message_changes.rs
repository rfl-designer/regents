use laravel::db;
use laravel::model::update;

use crate::actions::attachments::{self, discard};
use crate::actions::messages::{lock, recipient_user_ids};
use crate::actions::runs::stop_without_trigger;
use crate::events::MessageUpdated;
use crate::models::{Attachment, Channel, Member, Message, MessageChange};

/// Replaces the text of a `Message` that its author wrote and marks it edited. A mention in the new text is only text:
/// nothing here queues a `Run`, a push or an item of attention. `None` when the `Message` was deleted meanwhile.
pub async fn edit(message_id: i64, body: &str) -> laravel::Result<Option<MessageChange>> {
    db::transaction(async |tx| {
        let Some(mut message) = locked(message_id).await? else {
            return Ok(None);
        };
        if message.deleted_at.is_some() {
            return Ok(None);
        }

        update!(message {
            body: body,
            edited_at: laravel::now()
        })
        .await?;
        let attachments = Attachment::payloads_of(&[message.id])
            .await?
            .remove(&message.id)
            .unwrap_or_default();
        let change = MessageChange::of(&message, attachments);
        let updated = announcement(&message, &change).await?;
        tx.after_commit(|| async move { updated.dispatch().await }).await?;

        Ok(Some(change))
    })
    .await
}

/// Deletes a `Message` for real: no text, no file names, no `Attachment` row or file, and a `deleted_at` that makes the
/// page show only "Mensagem apagada" with its author and date. The `Thread` anchored in it stays. A `Queued` `Run` that
/// only it triggered stops. Deleting again changes nothing and announces nothing.
pub async fn delete(by: &Member, message_id: i64) -> laravel::Result<MessageChange> {
    db::transaction(async |tx| {
        let conversation = Channel::find_or_fail(Message::find_or_fail(message_id).await?.channel_id).await?;
        // The order of the publishers: the root, then the `Thread`, then what they trigger.
        lock(conversation.root_id()).await?;
        if conversation.id != conversation.root_id() {
            lock(conversation.id).await?;
        }
        let mut message = locked(message_id).await?.expect("the Message was just read");
        if message.deleted_at.is_some() {
            return Ok(MessageChange::of(&message, Vec::new()));
        }

        let paths = attachments::detach(message.id).await?;
        update!(message {
            body: "",
            file_names: "",
            deleted_at: laravel::now(),
            deleted_by: by.id
        })
        .await?;
        db::query!(tx, "UPDATE messages SET mentions = '{{}}' WHERE id = {message_id}")
            .statement()
            .await?;
        stop_without_trigger(message.id).await?;
        let change = MessageChange::of(&message, Vec::new());
        let updated = announcement(&message, &change).await?;
        tx.after_commit(|| async move {
            discard(paths).await;
            updated.dispatch().await
        })
        .await?;

        Ok(change)
    })
    .await
}

async fn locked(message_id: i64) -> laravel::Result<Option<Message>> {
    Message::query()
        .filter(Message::id.eq(message_id))
        .lock_for_update()
        .first()
        .await
}

async fn announcement(message: &Message, change: &MessageChange) -> laravel::Result<MessageUpdated> {
    let channel = Channel::find_or_fail(message.channel_id).await?;

    Ok(MessageUpdated {
        workspace_id: channel.workspace_id,
        payload: change.clone(),
        recipient_user_ids: recipient_user_ids(channel.id).await?,
    })
}
