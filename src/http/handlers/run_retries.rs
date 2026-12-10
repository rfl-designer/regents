use laravel::prelude::*;
use serde_json::json;

use crate::actions::run_retries::retry;
use crate::http::current_member::CurrentMember;
use crate::models::{Run, RunPayload};

/// "Reexecutar": a new `Run` in the same conversation. Only a participant may mention the `Agent`, so a reader who does
/// not participate gets a 403, and a user who cannot read the conversation gets a 404.
pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, run_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Response> {
    let channel = current.reading_channel(channel_id).await?;
    if !current.participates(channel.id).await? {
        return Ok((
            StatusCode::FORBIDDEN,
            Json(json!({ "error": "Só quem participa da conversa pode reexecutar." })),
        )
            .into_response());
    }
    let run = Run::query()
        .filter(Run::id.eq(run_id) & Run::channel_id.eq(channel.id))
        .first()
        .await?
        .or_abort(404)?;

    Ok(match retry(&run).await? {
        Ok(created) => (
            StatusCode::CREATED,
            Json(json!({ "run": RunPayload::new(&created, 0) })),
        )
            .into_response(),
        Err(refusal) => (StatusCode::CONFLICT, Json(json!({ "error": refusal.to_string() }))).into_response(),
    })
}
