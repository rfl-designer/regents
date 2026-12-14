use laravel::prelude::*;

use crate::actions::interactive_plans::request_document;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::interactive_plans::respond;
use crate::http::handlers::tasks::task_of;

/// "Pedir o documento de novo", when the `Run` after the confirmation ended without it.
pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    respond(&task, request_document(&current.member, &task).await).await
}
