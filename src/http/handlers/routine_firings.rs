use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::routines::{self, FireError};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::routines::{redirect_to, routine_of};
use crate::models::RoutinePolicy;

/// "Run now": a manual `Firing`, refused while the `Routine` is paused or has another one open.
pub async fn store(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let routine = routine_of(&current, id).await?;
    current.member.authorize(RoutinePolicy::run_now, &routine).await?;

    match routines::fire_now(&routine, &current.member).await {
        Ok(_) => Ok(redirect_to(&routine)),
        Err(FireError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with("routine", refusal.to_string()).into()),
    }
}
