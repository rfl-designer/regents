use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde::{Deserialize, Serialize};

use crate::actions::do_not_disturb::{MAX_MINUTES, Period, start, stop};
use crate::models::User;

#[derive(Clone, Copy, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum Until {
    Tomorrow,
    Forever,
}

/// Either `minutes` or `until`, never both.
#[laravel::input]
#[validate(authenticated)]
pub struct UpdateDoNotDisturb {
    pub minutes: Option<i64>,
    #[validate(invalid = "Escolha até amanhã ou até desligar.")]
    pub until: Option<Until>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<UpdateDoNotDisturb>,
) -> laravel::Result<Redirect> {
    let period = match (form.minutes, form.until) {
        (Some(minutes), None) if (1..=MAX_MINUTES).contains(&minutes) => Period::Minutes(minutes),
        (None, Some(Until::Tomorrow)) => Period::Tomorrow,
        (None, Some(Until::Forever)) => Period::Forever,
        _ => {
            return Err(InvalidInput::new()
                .with(
                    "minutes",
                    "Escolha de 1 minuto a 7 dias, ou até amanhã, ou até desligar.",
                )
                .into());
        }
    };
    start(&user, period).await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    stop(&user).await?;

    Ok(Redirect::back())
}
