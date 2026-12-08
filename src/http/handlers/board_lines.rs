use laravel::prelude::*;

use crate::actions::boards::create_line;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::boards::{board_of, configurable};
use crate::http::handlers::columns::respond;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreBoardLine {
    pub implementer_id: i64,
    pub reviewer_id: i64,
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreBoardLine>,
) -> laravel::Result<Redirect> {
    let channel = configurable(&current, id).await?;
    let board = board_of(&channel).await?;
    let outcome = create_line(&channel, &board, form.implementer_id, form.reviewer_id).await;

    respond(&current, &channel, outcome)
}
