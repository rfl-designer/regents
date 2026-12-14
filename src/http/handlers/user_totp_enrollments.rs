use laravel::prelude::*;

use crate::actions::totp;
use crate::models::User;

/// Cancels only a `pending` TOTP, with no password: one confirmed meanwhile stays, so a late cancel never removes it.
pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    totp::cancel_pending(&user).await?;

    Ok(Redirect::back())
}
