use laravel::prelude::*;

use crate::actions::interactive_plans::{clear_draft, node_of, save_draft};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::interactive_plans::respond;
use crate::http::handlers::tasks::task_of;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateDraft {
    pub option: Option<String>,
    pub text: Option<String>,
}

/// The `Member` writes or replaces the draft of an answer on a node of the Fronteira.
pub async fn update(
    current: CurrentMember,
    Params((_, channel_id, id, node_id)): Params<(i64, i64, i64, i64)>,
    Valid(form): Valid<UpdateDraft>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;
    let node = node_of(&task, node_id).await?.or_abort(404)?;

    respond(
        &task,
        save_draft(&current.member, &task, node.id, form.option, form.text).await,
    )
    .await
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, id, node_id)): Params<(i64, i64, i64, i64)>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;
    let node = node_of(&task, node_id).await?.or_abort(404)?;

    respond(&task, clear_draft(&task, node.id).await).await
}
