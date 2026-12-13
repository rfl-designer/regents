use laravel::prelude::*;

use crate::actions::tasks::move_task;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::columns::column_of;
use crate::http::handlers::tasks::{respond, task_of};
use crate::models::InterviewStyle;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreMove {
    pub column_id: i64,
    pub style: Option<InterviewStyle>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<StoreMove>,
) -> laravel::Result<Redirect> {
    let (channel, task) = task_of(&current, channel_id, id).await?;
    let column = column_of(&channel, form.column_id).await?;

    respond(
        move_task(&current.member, &task, column.id, form.style).await,
        "column_id",
    )
}
