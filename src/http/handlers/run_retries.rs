use laravel::prelude::*;
use serde_json::json;

use crate::actions::run_retries::{RetryError, payload_of, retry};
use crate::http::current_member::CurrentMember;
use crate::models::Run;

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

    Ok(match retry(&run, &current.member).await? {
        Ok(created) => (
            StatusCode::CREATED,
            Json(json!({ "run": payload_of(&created, 0).await? })),
        )
            .into_response(),
        Err(refusal) => {
            let budget = matches!(refusal, RetryError::BudgetExhausted(_));
            let refused = json!({ "error": refusal.to_string(), "budget_exhausted": budget });

            (StatusCode::CONFLICT, Json(refused)).into_response()
        }
    })
}
