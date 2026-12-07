use laravel::prelude::*;

use crate::actions::boards::{create_board, set_limit};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::models::{Board, Channel, ConversationKind, can_configure};

pub async fn store(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let channel = configurable(&current, id).await?;
    create_board(&channel).await?;

    Ok(channels::board_redirect(current.workspace.id, channel.id))
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateBoard {
    #[validate(between(1, 100).message("O limite vai de 1 a 100."))]
    pub handoff_limit: i32,
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateBoard>,
) -> laravel::Result<Redirect> {
    let channel = configurable(&current, id).await?;
    set_limit(&channel, &board_of(&channel).await?, form.handoff_limit).await?;

    Ok(channels::board_redirect(current.workspace.id, channel.id))
}

/// A `Channel` where the `Member` participates and may configure the `Board`. A `DirectMessage` has none.
pub async fn configurable(current: &CurrentMember, id: i64) -> laravel::Result<Channel> {
    let channel = boarded(current, id).await?;
    laravel::abort_unless(can_configure(&current.member, &channel), 403)?;

    Ok(channel)
}

/// A `Channel` that can have a `Board`, with the `Member` in it.
pub async fn boarded(current: &CurrentMember, id: i64) -> laravel::Result<Channel> {
    let channel = current.participating_channel(id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;

    Ok(channel)
}

pub async fn board_of(channel: &Channel) -> laravel::Result<Board> {
    Board::query()
        .filter(Board::channel_id.eq(channel.id))
        .first()
        .await?
        .or_abort(404)
}
