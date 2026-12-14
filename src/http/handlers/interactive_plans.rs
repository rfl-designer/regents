use laravel::prelude::*;
use serde_json::json;

use crate::actions::interactive_plans::{PlanError, change_style, payload};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::tasks::task_of;
use crate::models::{InterviewStyle, Task};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePlan {
    pub style: InterviewStyle,
}

/// The `Quadro` of the `Task`, for whoever sees the `Task`.
pub async fn show(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    Ok(Json(payload(&task).await?.or_abort(404)?).into_response())
}

/// "Mudar estilo": the next `Run` reads the protocol of the new style.
pub async fn update(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<UpdatePlan>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    respond(&task, change_style(&current.member, &task, form.style).await).await
}

/// The `Quadro` after an action of a `Member`, or the refusal with its status.
pub async fn respond(task: &Task, outcome: Result<(), PlanError>) -> laravel::Result<Response> {
    let status = match outcome {
        Ok(()) => return Ok(Json(payload(task).await?.or_abort(404)?).into_response()),
        Err(PlanError::Database(error)) => return Err(error),
        Err(PlanError::NotHere | PlanError::WrongState | PlanError::NotOnFrontier | PlanError::RunOnTheWay) => {
            StatusCode::CONFLICT
        }
        Err(PlanError::BadAnswer | PlanError::NothingToSend) => StatusCode::UNPROCESSABLE_ENTITY,
    };
    let message = outcome.expect_err("a refusal").to_string();

    Ok((status, Json(json!({ "message": message }))).into_response())
}
