use laravel::inertia::Inertia;
use laravel::prelude::*;

use crate::actions::totp;
use crate::models::User;

/// Cancels only a `pending` TOTP, with no password: one confirmed meanwhile stays, so a late cancel never removes it.
pub async fn destroy(Authenticated(user): Authenticated<User>, inertia: Inertia) -> laravel::Result<Redirect> {
    totp::cancel_pending(&user).await?;
    inertia.clear_history();

    Ok(Redirect::back())
}
