use laravel::prelude::*;

use crate::actions::interactive_plans::send_round;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::interactive_plans::respond;
use crate::http::handlers::tasks::task_of;

/// "Enviar rodada": every draft becomes an answer, and the `Agent` of the `Column` reads them in its next `Run`.
pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    respond(&task, send_round(&current.member, &task).await).await
}
