use laravel::prelude::*;

use crate::actions::channels::add_participant;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::models::{ChannelVisibility, ConversationKind, Member};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreParticipant {
    pub member_id: i64,
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreParticipant>,
) -> laravel::Result<Redirect> {
    let channel = current.participating_channel(id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;
    laravel::abort_if(channel.visibility != ChannelVisibility::Private, 403)?;
    let target = Member::query()
        .filter(
            Member::id.eq(form.member_id)
                & Member::workspace_id.eq(current.workspace.id)
                & Member::removed_at.is_null(),
        )
        .first()
        .await?
        .or_abort(404)?;
    add_participant(&target, &channel).await?;

    Ok(channels::redirect(current.workspace.id, channel.id))
}
