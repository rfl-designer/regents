use laravel::prelude::*;

use crate::actions::read_markers::{ReadMarkerState, advance};
use crate::http::current_member::CurrentMember;
use crate::models::{Channel, Message};

#[laravel::input]
#[validate(authenticated)]
pub struct MarkerMessage {
    pub message_id: i64,
}

impl MarkerMessage {
    /// The `Message` of the body, which must be in `channel`; otherwise 404.
    pub async fn in_channel(&self, channel: &Channel) -> laravel::Result<Message> {
        Message::query()
            .filter(Message::id.eq(self.message_id) & Message::channel_id.eq(channel.id))
            .first()
            .await?
            .or_abort(404)
    }
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<MarkerMessage>,
) -> laravel::Result<Json<ReadMarkerState>> {
    let channel = current.participating_channel(id).await?;
    let message = form.in_channel(&channel).await?;

    Ok(Json(advance(&current.member, &channel, &message).await?))
}
