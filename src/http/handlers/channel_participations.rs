use laravel::prelude::*;

use crate::actions::channels::{enter_channel, leave_channel};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::models::ConversationKind;

pub async fn store(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let (channel, _) = current.visible_channel(id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;
    enter_channel(&current.member, &channel).await?;

    Ok(channels::redirect(current.workspace.id, channel.id))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let channel = current.participating_channel(id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;
    leave_channel(&current.member, &channel).await?;

    Ok(Redirect::to(format!("/workspaces/{}", current.workspace.id)))
}
