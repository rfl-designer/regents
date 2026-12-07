use laravel::prelude::*;
use serde_json::json;

use crate::actions::agent_sessions::{ResetError, reset_session};
use crate::http::current_member::CurrentMember;
use crate::models::ConversationKind;

pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, agent_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Response> {
    let conversation = current.participating_channel(channel_id).await?;
    laravel::abort_if(conversation.kind == ConversationKind::Thread, 404)?;
    let agent = current.agent(agent_id).await?;

    match reset_session(&conversation, agent.id, &current.member).await {
        Ok(()) => Ok(StatusCode::NO_CONTENT.into_response()),
        Err(ResetError::Database(error)) => Err(error),
        Err(ResetError::NotFound) => Ok((
            StatusCode::NOT_FOUND,
            Json(json!({ "error": format!("Não há Session de @{} nesta conversa", agent.name) })),
        )
            .into_response()),
        Err(ResetError::Running) => Ok((
            StatusCode::CONFLICT,
            Json(json!({ "error": format!("Pare o Run de @{} antes de reiniciar", agent.name) })),
        )
            .into_response()),
    }
}
