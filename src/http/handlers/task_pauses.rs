use laravel::prelude::*;

use crate::actions::tasks::{pause_task, resume_task};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::tasks::{respond, task_of};

pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    respond(pause_task(&current.member, &task).await, "task")
}

/// Resumes a paused `Task`, or asks the `Agent` of the `Column` for one more `Run`.
pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    respond(resume_task(&current.member, &task).await, "task")
}
