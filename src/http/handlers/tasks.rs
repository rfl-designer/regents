use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::tasks::{TaskError, create_task};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::boards::{board_of, boarded};
use crate::http::handlers::channels;
use crate::http::handlers::columns::column_of;
use crate::models::{Channel, InterviewStyle, Task};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreTask {
    pub column_id: i64,
    pub style: Option<InterviewStyle>,
    #[validate(required.message("Dê um título à Task."), max_length(200).message("O título tem até 200 caracteres."))]
    pub title: String,
    #[validate(max_length(8_000).message("A descrição tem até 8000 caracteres."))]
    pub description: Option<String>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreTask>,
) -> laravel::Result<Redirect> {
    let channel = boarded(&current, id).await?;
    let column = column_of(&channel, form.column_id).await?;
    if form.title.trim().is_empty() || form.title.contains('\0') {
        return Err(InvalidInput::new()
            .with("title", "Dê um título à Task.".to_owned())
            .into());
    }
    let description = form.description.unwrap_or_default().replace('\0', "");
    create_task(
        &current.member,
        &channel,
        &column,
        &form.title,
        &description,
        form.style,
    )
    .await?;

    Ok(channels::board_redirect(current.workspace.id, channel.id))
}

/// A `Task` of the `Board` of a `Channel` where the `Member` participates.
pub async fn task_of(current: &CurrentMember, channel_id: i64, id: i64) -> laravel::Result<(Channel, Task)> {
    let channel = boarded(current, channel_id).await?;
    let board = board_of(&channel).await?;
    let task = Task::query()
        .filter(Task::id.eq(id) & Task::board_id.eq(board.id))
        .first()
        .await?
        .or_abort(404)?;

    Ok((channel, task))
}

/// Back to the page the person acted on, or the refusal under `field`.
pub fn respond(outcome: Result<(), TaskError>, field: &'static str) -> laravel::Result<Redirect> {
    match outcome {
        Ok(()) => Ok(Redirect::back()),
        Err(TaskError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with(field, refusal.to_string()).into()),
    }
}
