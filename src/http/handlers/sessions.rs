use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::totp::{self, PENDING_LOGIN, PendingLogin};
use crate::http::handlers::home;
use crate::http::handlers::two_factor_challenges::NEEDS_AUTHENTICATOR;
use crate::models::{PushSubscription, User};
use crate::support::tailscale::via_funnel;

#[laravel::input]
#[validate(anyone)]
pub struct Login {
    #[validate(required)]
    pub email: String,
    #[validate(required)]
    pub password: Password,
    #[serde(default)]
    pub remember: bool,
}

#[laravel::auth::page(login)]
pub async fn create() -> Page {
    inertia::render("auth/Login", props! {})
}

pub async fn store(auth: Auth<User>, session: Session, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let email = login.email.trim().to_lowercase();
    let key = format!("login:{email}|{}", login.request().ip());

    rate_limit::attempt(&key, Limit::per_minute(5)).await??;

    if via_funnel(login.request()) {
        return start_second_factor(&auth, &session, &email, &login).await;
    }

    auth.attempt(&email, &login.password)
        .remember(login.remember)
        .await
        .map_err(|error| match error.is::<InvalidInput>() {
            true => InvalidInput::new().with("email", "E-mail ou senha inválidos.").into(),
            false => error,
        })?;

    Ok(Redirect::intended(home::show, ()))
}

/// Through Funnel the password opens no session: it only starts the wait for the code.
async fn start_second_factor(
    auth: &Auth<User>,
    session: &Session,
    email: &str,
    login: &ValidRequest<Login>,
) -> laravel::Result<Redirect> {
    let user = auth
        .validate(email, &login.password)
        .await?
        .ok_or_else(|| InvalidInput::new().with("email", "E-mail ou senha inválidos."))?;
    if !totp::is_active_for(&user).await? {
        return Err(InvalidInput::new().with("email", NEEDS_AUTHENTICATOR).into());
    }
    session.put(
        PENDING_LOGIN,
        PendingLogin {
            user_id: user.id,
            remember: login.remember,
            started_at: laravel::now().timestamp().as_second(),
        },
    );

    Ok(Redirect::to("/two-factor"))
}

#[laravel::query]
pub struct Leaving {
    endpoint: Option<String>,
}

/// The browser that logs out names its push endpoint: it leaves the list now, so the next person at that browser gets
/// none of this `User`'s pushes. Another `User`'s endpoint stays.
pub async fn destroy(auth: Auth<User>, inertia: Inertia, Query(leaving): Query<Leaving>) -> laravel::Result<Redirect> {
    if let (Some(user), Some(endpoint)) = (auth.user().await?, leaving.endpoint) {
        PushSubscription::query()
            .filter(PushSubscription::user_id.eq(user.id) & PushSubscription::endpoint.eq(endpoint))
            .delete()
            .await?;
    }
    auth.logout().await?;
    // The pages kept in the history of this tab, the enrollment of a TOTP among them, no longer decrypt.
    inertia.clear_history();

    Ok(redirect!(create))
}
