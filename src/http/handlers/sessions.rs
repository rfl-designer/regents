use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Inertia, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::http::handlers::home;
use crate::models::{PushSubscription, User};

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

pub async fn store(auth: Auth<User>, login: ValidRequest<Login>) -> laravel::Result<Redirect> {
    let email = login.email.trim().to_lowercase();
    let key = format!("login:{email}|{}", login.request().ip());

    rate_limit::attempt(&key, Limit::per_minute(5)).await??;

    auth.attempt(&email, &login.password)
        .remember(login.remember)
        .await
        .map_err(|error| match error.is::<InvalidInput>() {
            true => InvalidInput::new().with("email", "E-mail ou senha inválidos.").into(),
            false => error,
        })?;

    Ok(Redirect::intended(home::show, ()))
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
