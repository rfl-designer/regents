use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::Inertia;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::totp::{self, TotpError, VERIFIED};
use crate::models::User;
use crate::support::tailscale::login_of;

const TOO_MANY: &str = "Muitas tentativas. Espere um minuto e tente de novo.";

#[laravel::input]
#[validate(authenticated)]
pub struct ConfirmTotp {
    #[validate(required.message("Informe o código."))]
    pub code: String,
}

#[laravel::input]
#[validate(authenticated)]
pub struct RemoveTotp {
    pub current_password: Option<Password>,
}

/// The preferences page is the enrollment screen: it shows the QR code while the TOTP is `pending`.
pub async fn store(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    totp::generate(&user).await.map_err(code_error)?;

    Ok(Redirect::back())
}

/// The first code confirmed here also verifies this session.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    session: Session,
    inertia: Inertia,
    form: ValidRequest<ConfirmTotp>,
) -> laravel::Result<Redirect> {
    // The card keeps the QR code on screen: the limit shows as an error of the field, not as the error page.
    if rate_limit::attempt(&format!("totp:{}", user.id), Limit::per_minute(5))
        .await?
        .is_err()
    {
        return Err(InvalidInput::new().with("code", TOO_MANY).into());
    }
    totp::confirm(&user, &form.code).await.map_err(code_error)?;
    session.put(VERIFIED, user.id);
    inertia.clear_history();

    Ok(Redirect::back())
}

/// Removing asks the same as the change of password; the other browsers lose their sessions and remember cookies, and
/// this one signs in again with a new remember cookie. A `pending` TOTP goes by `user_totp_enrollments::destroy`.
pub async fn destroy(
    auth: Auth<User>,
    session: Session,
    inertia: Inertia,
    form: ValidRequest<RemoveTotp>,
) -> laravel::Result<Redirect> {
    let user = auth.user().await?.or_abort(401)?;
    if !totp::is_active_for(&user).await? {
        return Ok(Redirect::back());
    }
    let vouched = login_of(form.request()).is_some_and(|login| user.tailscale_login == Some(login));
    if !vouched {
        if rate_limit::attempt(&format!("password:{}", user.id), Limit::per_minute(5))
            .await?
            .is_err()
        {
            return Err(InvalidInput::new().with("current_password", TOO_MANY).into());
        }
        let known = match &form.current_password {
            Some(current) => auth.validate(&user.email, current).await?.is_some(),
            None => false,
        };
        if !known {
            return Err(InvalidInput::new()
                .with("current_password", "A senha atual não confere.")
                .into());
        }
    }
    // The TOTP goes last: if a step before fails, it is still active and a new try does it all again.
    totp::end_sessions(&user, Some(&session.id())).await?;
    // The guard reuses the token on the loaded `User`: this one comes without it, so the cookie gets a new token.
    let fresh = User::find_or_fail(user.id).await?;
    auth.login(&fresh).remember(true).await?;
    totp::remove(&user).await?;
    inertia.clear_history();
    session.put(VERIFIED, user.id);

    Ok(Redirect::back())
}

fn code_error(error: TotpError) -> laravel::Error {
    match error {
        TotpError::Database(error) => error,
        refused => InvalidInput::new().with("code", refused.to_string()).into(),
    }
}
