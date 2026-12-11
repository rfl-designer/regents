use laravel::prelude::*;
use laravel::str::Uuid;
use laravel::validation::{Field, InputValue, RuleError, ValidationRule};
use serde_json::json;

use crate::actions::message_changes;
use crate::actions::messages::{PublishError, PublishTarget, Published, publish_with_attachments};
use crate::http::current_member::CurrentMember;
use crate::models::{ConversationKind, Message, MessagePage};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreMessage {
    #[validate(
        required_without(attachment_ids).message("Escreva a mensagem."),
        max_length(40_000).message("A mensagem tem no máximo 40 000 caracteres."),
        NotBlank,
    )]
    pub body: Option<String>,
    pub client_id: Uuid,
    /// Uploads of the sender that this `Message` takes.
    #[validate(
        max_items(10).message("Anexe no máximo 10 arquivos."),
        distinct.message("Anexo repetido.")
    )]
    #[serde(default)]
    pub attachment_ids: Vec<i64>,
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMessage {
    #[validate(
        required.message("Escreva a mensagem."),
        max_length(40_000).message("A mensagem tem no máximo 40 000 caracteres."),
        NotBlank,
    )]
    pub body: String,
}

/// `required` only treats ASCII whitespace as blank; this also refuses Unicode spaces such as NBSP,
/// and NUL, which Postgres rejects in `text` columns. A `Message` with attachments may have no text.
struct NotBlank;

impl ValidationRule for NotBlank {
    async fn validate(&self, field: &Field<'_>) -> Result<(), RuleError> {
        let has_attachments = field
            .input
            .get("attachment_ids")
            .is_some_and(|ids| matches!(ids, InputValue::Array(ids) if !ids.is_empty()));
        match field.value.and_then(InputValue::as_str) {
            Some(body) if body.contains('\0') || (body.trim().is_empty() && !has_attachments) => {
                Err(RuleError::invalid("Escreva a mensagem.".to_owned()))
            }
            _ => Ok(()),
        }
    }
}

#[laravel::query]
pub struct Before {
    pub before: Option<i64>,
}

pub async fn index(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Query(query): Query<Before>,
) -> laravel::Result<Json<MessagePage>> {
    let channel = current.reading_channel(id).await?;

    Ok(Json(
        MessagePage::before(&channel, query.before, &current.member, current.user.language()).await?,
    ))
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreMessage>,
) -> laravel::Result<Response> {
    let channel = current.participating_channel(id).await?;
    laravel::abort_if(
        channel.kind == ConversationKind::Thread && !channel.is_task_thread(),
        404,
    )?;

    respond(
        publish_with_attachments(
            &current.member,
            PublishTarget::Conversation(&channel),
            form.body.as_deref().unwrap_or_default(),
            form.client_id,
            &form.attachment_ids,
        )
        .await,
    )
}

/// 201 for a new `Message`, 200 for one that a retry sends again, 409 for a refusal that the sender can read.
pub fn respond(published: Result<Published, PublishError>) -> laravel::Result<Response> {
    Ok(match published {
        Ok(Published::Created(message)) => (StatusCode::CREATED, Json(json!({ "message": message }))).into_response(),
        Ok(Published::Existing(message)) => Json(json!({ "message": message })).into_response(),
        Err(error @ (PublishError::ClientIdConflict | PublishError::DirectClosed(_))) => {
            (StatusCode::CONFLICT, Json(json!({ "error": error.to_string() }))).into_response()
        }
        Err(error @ PublishError::InvalidAttachments) => (
            StatusCode::UNPROCESSABLE_ENTITY,
            Json(json!({ "message": error.to_string(), "errors": { "attachment_ids": [error.to_string()] } })),
        )
            .into_response(),
        Err(PublishError::Database(error)) => return Err(error),
    })
}

/// The `Message` `id` of the conversation `channel_id`, when the `Member` reads it and nobody deleted it.
async fn found(current: &CurrentMember, channel_id: i64, id: i64) -> laravel::Result<Message> {
    let channel = current.reading_channel(channel_id).await?;

    Message::query()
        .filter(Message::id.eq(id) & Message::channel_id.eq(channel.id))
        .first()
        .await?
        .or_abort(404)
}

/// Only the `Member` who wrote the `Message` edits its text, whatever their role.
pub async fn update(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<UpdateMessage>,
) -> laravel::Result<Json<serde_json::Value>> {
    let message = found(&current, channel_id, id).await?;
    laravel::abort_unless(message.member_id == Some(current.member.id), 403)?;

    let change = message_changes::edit(message.id, &form.body).await?.or_abort(404)?;

    Ok(Json(json!({ "message": change })))
}

/// The author deletes their own `Message`; an `Owner` or `Admin` deletes any, an `Agent`'s too.
pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Json<serde_json::Value>> {
    let message = found(&current, channel_id, id).await?;
    laravel::abort_unless(
        message.member_id == Some(current.member.id) || current.member.can_moderate_messages(),
        403,
    )?;

    Ok(Json(
        json!({ "message": message_changes::delete(&current.user, &current.member, message.id).await? }),
    ))
}
