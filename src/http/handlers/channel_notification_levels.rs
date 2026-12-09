use laravel::prelude::*;

use crate::actions::notification_levels::{Effective, choose, clear, effective_level};
use crate::http::current_member::CurrentMember;
use crate::models::NotificationLevel;

#[laravel::input]
#[validate(authenticated)]
pub struct ChooseLevel {
    pub level: NotificationLevel,
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<ChooseLevel>,
) -> laravel::Result<Json<Effective>> {
    let conversation = current.participating_channel(id).await?;
    choose(&current.member, &conversation, form.level).await?;

    Ok(Json(effective_level(&current.member, &conversation).await?))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Json<Effective>> {
    let conversation = current.participating_channel(id).await?;
    clear(&current.member, &conversation).await?;

    Ok(Json(effective_level(&current.member, &conversation).await?))
}
