use laravel::prelude::*;
use serde_json::json;

use crate::actions::run_retries::payload_of;
use crate::actions::runs::{details, stop};
use crate::http::current_member::CurrentMember;
use crate::models::{RetryBlock, Run, RunStatus};
use crate::support::i18n::tr;

/// The "Detalhes do `Run`" panel: the readers of the conversation see it, with the `stderr`; everyone else gets a 404.
pub async fn show(
    current: CurrentMember,
    Params((_, channel_id, run_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Json<serde_json::Value>> {
    laravel::abort_unless(current.reads(channel_id).await?, 404)?;
    let run = Run::query()
        .filter(Run::id.eq(run_id) & Run::channel_id.eq(channel_id))
        .first()
        .await?
        .or_abort(404)?;

    let mut details = details(&run).await?;
    if run.status != RunStatus::Completed && run.status.is_terminal() && !current.participates(channel_id).await? {
        details.retry_block = Some(RetryBlock::NotParticipant);
    }
    details.error = details
        .error
        .map(|error| tr(current.user.language(), &error).into_owned());

    Ok(Json(json!({ "run": details })))
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, run_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Json<serde_json::Value>> {
    let channel = current.participating_channel(channel_id).await?;
    let run = Run::query()
        .filter(Run::id.eq(run_id) & Run::channel_id.eq(channel.id))
        .first()
        .await?
        .or_abort(404)?;

    let run = stop(&run).await?;

    Ok(Json(json!({ "run": payload_of(&run, 0).await? })))
}
