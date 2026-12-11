use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::routines;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::routines::{redirect_to, routine_of};
use crate::models::RoutinePolicy;

pub async fn store(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let routine = routine_of(&current, id).await?;
    current.member.authorize(RoutinePolicy::pause, &routine).await?;
    let reason = format!("Pausada por {}.", current.user.name);

    Ok(redirect_to(&routines::pause(&current.user, &routine, &reason).await?))
}

/// Resumes the `Routine` at the next hour of its schedule.
pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let routine = routine_of(&current, id).await?;
    current.member.authorize(RoutinePolicy::resume, &routine).await?;
    let resumed = routines::resume(&current.user, &routine)
        .await
        .map_err(|error| match error {
            routines::RoutineError::Database(error) => error,
            refusal => InvalidInput::new().with("routine", refusal.to_string()).into(),
        })?;

    Ok(redirect_to(&resumed))
}
