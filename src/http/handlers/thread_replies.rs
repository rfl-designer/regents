use laravel::prelude::*;
use serde_json::json;

use crate::actions::messages::{PublishTarget, publish_message};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::messages::{StoreMessage, respond};
use crate::models::{ConversationKind, Message};

pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, message_id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<StoreMessage>,
) -> laravel::Result<Response> {
    let conversation = current.participating_channel(channel_id).await?;
    let parent = Message::query()
        .filter(Message::id.eq(message_id) & Message::channel_id.eq(conversation.id))
        .first()
        .await?
        .or_abort(404)?;
    if conversation.kind == ConversationKind::Thread {
        return Ok((
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "error": "Não há Thread dentro de Thread." })),
        )
            .into_response());
    }

    respond(
        publish_message(
            &current.member,
            PublishTarget::Reply {
                root: &conversation,
                parent: &parent,
            },
            &form.body,
            form.client_id,
        )
        .await,
    )
}
