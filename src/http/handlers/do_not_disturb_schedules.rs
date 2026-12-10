use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::do_not_disturb::{clear_schedule, set_schedule};
use crate::models::User;

/// `from` and `to` read "HH:MM"; `days` counts Monday as 1 and Sunday as 7.
#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSchedule {
    #[validate(required)]
    pub from: String,
    #[validate(required)]
    pub to: String,
    pub days: Vec<u8>,
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<UpdateSchedule>,
) -> laravel::Result<Redirect> {
    let (from, to) = (minutes_of(&form.from), minutes_of(&form.to));
    let days_fit = !form.days.is_empty() && form.days.iter().all(|day| (1..=7).contains(day));
    let (Some(from), Some(to)) = (from, to) else {
        return Err(InvalidInput::new().with("from", "Use horas no formato HH:MM.").into());
    };
    if from == to || !days_fit {
        return Err(InvalidInput::new()
            .with("days", "Escolha início e fim diferentes e ao menos um dia da semana.")
            .into());
    }
    let days = form.days.iter().fold(0, |marked, day| marked | 1 << (day - 1));
    set_schedule(&user, from, to, days).await?;

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    clear_schedule(&user).await?;

    Ok(Redirect::back())
}

fn minutes_of(text: &str) -> Option<i32> {
    let digits = |range: std::ops::Range<usize>| -> Option<i32> {
        let part = text.get(range)?;
        part.bytes()
            .all(|byte| byte.is_ascii_digit())
            .then(|| part.parse().ok())?
    };
    let (hour, minute) = (digits(0..2)?, digits(3..5)?);

    (text.len() == 5 && text.as_bytes()[2] == b':' && hour < 24 && minute < 60).then_some(hour * 60 + minute)
}
