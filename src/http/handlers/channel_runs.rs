use laravel::prelude::*;
use serde_json::json;

use crate::actions::approvals::pending_count;
use crate::actions::runs::stop;
use crate::http::current_member::CurrentMember;
use crate::models::{Run, RunPayload};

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
    let pending = pending_count(run.id).await?;

    Ok(Json(json!({ "run": RunPayload::new(&run, pending) })))
}
