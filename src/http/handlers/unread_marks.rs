use laravel::prelude::*;

use crate::actions::read_markers::{ReadMarkerState, mark_unread};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::read_markers::MarkerMessage;

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<MarkerMessage>,
) -> laravel::Result<Json<ReadMarkerState>> {
    let channel = current.participating_channel(id).await?;
    let message = form.in_channel(&channel).await?;

    Ok(Json(mark_unread(&current.member, &channel, &message).await?))
}
