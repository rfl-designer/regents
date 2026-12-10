use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::notification_levels::{Effective, MuteFor, choose, clear, effective_level, mute};
use crate::http::current_member::CurrentMember;
use crate::models::NotificationLevel;

#[laravel::input]
#[validate(authenticated)]
pub struct ChooseLevel {
    #[validate(invalid = "Escolha o nível: Todas, Menções ou Nada.")]
    pub level: NotificationLevel,
    /// How long `Nothing` lasts; it only goes with `Nothing`, and without it `Nothing` is permanent.
    #[serde(rename = "for")]
    #[validate(invalid = "Escolha 1 hora, 8 horas ou até amanhã.")]
    pub duration: Option<MuteFor>,
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<ChooseLevel>,
) -> laravel::Result<Json<Effective>> {
    let conversation = current.participating_channel(id).await?;
    match (form.level, form.duration) {
        (NotificationLevel::Nothing, duration) => mute(&current.member, &conversation, duration).await?,
        (level, None) => choose(&current.member, &conversation, level).await?,
        (_, Some(_)) => {
            return Err(InvalidInput::new()
                .with("for", "Só dá para silenciar por um tempo com o nível Nada.")
                .into());
        }
    }

    Ok(Json(effective_level(&current.member, &conversation).await?))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Json<Effective>> {
    let conversation = current.participating_channel(id).await?;
    clear(&current.member, &conversation).await?;

    Ok(Json(effective_level(&current.member, &conversation).await?))
}
