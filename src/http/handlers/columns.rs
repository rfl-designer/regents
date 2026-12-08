use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::boards::{BoardError, ColumnInput, remove_column, save_column};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::boards::{board_of, configurable};
use crate::http::handlers::channels;
use crate::models::{BoardColumn, Channel, ColumnKind};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreColumn {
    #[validate(required.message("Dê um nome à coluna."), max_length(40).message("O nome tem até 40 caracteres."))]
    pub name: String,
    pub kind: ColumnKind,
    pub agent_id: Option<i64>,
    #[validate(max_length(4_000).message("A instrução tem até 4000 caracteres."))]
    pub instruction: Option<String>,
    pub next_column_id: Option<i64>,
    pub position: Option<i32>,
    pub after_column_id: Option<i64>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreColumn>,
) -> laravel::Result<Redirect> {
    let channel = configurable(&current, id).await?;
    save(&current, &channel, None, form).await
}

pub async fn update(
    current: CurrentMember,
    Params((_, id, column_id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<StoreColumn>,
) -> laravel::Result<Redirect> {
    let channel = configurable(&current, id).await?;
    let column = column_of(&channel, column_id).await?;
    save(&current, &channel, Some(&column), form).await
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, id, column_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let channel = configurable(&current, id).await?;
    let column = column_of(&channel, column_id).await?;

    respond(&current, &channel, remove_column(&channel, &column).await)
}

/// A `Column` of the `Board` of `channel`.
pub async fn column_of(channel: &Channel, id: i64) -> laravel::Result<BoardColumn> {
    let board = board_of(channel).await?;

    BoardColumn::query()
        .filter(BoardColumn::id.eq(id) & BoardColumn::board_id.eq(board.id))
        .first()
        .await?
        .or_abort(404)
}

async fn save(
    current: &CurrentMember,
    channel: &Channel,
    column: Option<&BoardColumn>,
    form: StoreColumn,
) -> laravel::Result<Redirect> {
    if form.name.trim().is_empty() || form.name.contains('\0') {
        return Err(InvalidInput::new()
            .with("name", "Dê um nome à coluna.".to_owned())
            .into());
    }
    let input = ColumnInput {
        name: form.name,
        kind: form.kind,
        agent_id: form.agent_id,
        instruction: form.instruction.map(|text| text.replace('\0', "")),
        next_column_id: form.next_column_id,
        position: form.position,
        after_column_id: form.after_column_id,
    };
    let saved = save_column(channel, &board_of(channel).await?, column, input).await;

    respond(current, channel, saved)
}

pub(crate) fn respond(
    current: &CurrentMember,
    channel: &Channel,
    outcome: Result<(), BoardError>,
) -> laravel::Result<Redirect> {
    let field = match &outcome {
        Err(BoardError::AgentOutside) => "agent_id",
        Err(BoardError::LineTaken) => "line",
        Err(BoardError::BadDestination) => "next_column_id",
        _ => "name",
    };
    match outcome {
        Ok(()) => Ok(channels::board_redirect(current.workspace.id, channel.id)),
        Err(BoardError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with(field, refusal.to_string()).into()),
    }
}
