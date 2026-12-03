use laravel::prelude::*;
use laravel::str::Uuid;
use serde_json::json;

use crate::actions::messages::{PublishError, Published, publish_message};
use crate::http::current_member::CurrentMember;
use crate::models::MessagePage;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreMessage {
    #[validate(
        required.message("Escreva a mensagem."),
        max_length(40_000).message("A mensagem tem no máximo 40 000 caracteres."),
    )]
    pub body: String,
    pub client_id: Uuid,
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
    let channel = current.participating_channel(id).await?;

    Ok(Json(MessagePage::before(channel.id, query.before).await?))
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreMessage>,
) -> laravel::Result<Response> {
    let channel = current.participating_channel(id).await?;

    Ok(
        match publish_message(&current.member, &channel, &form.body, form.client_id).await {
            Ok(Published::Created(message)) => {
                (StatusCode::CREATED, Json(json!({ "message": message }))).into_response()
            }
            Ok(Published::Existing(message)) => Json(json!({ "message": message })).into_response(),
            Err(error @ PublishError::ClientIdConflict) => {
                (StatusCode::CONFLICT, Json(json!({ "error": error.to_string() }))).into_response()
            }
            Err(PublishError::Database(error)) => return Err(error),
        },
    )
}
