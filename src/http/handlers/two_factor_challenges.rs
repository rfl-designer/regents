use laravel::auth::Auth;
use laravel::inertia::{self, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::totp::{self, PENDING_LOGIN, PendingLogin, TotpError, VERIFIED};
use crate::http::handlers::home;
use crate::models::User;

pub const NEEDS_AUTHENTICATOR: &str = "Pela internet, esta conta precisa de um app autenticador. Cadastre um na tela de preferências, a partir da Tailnet.";
const EXPIRED: &str = "O tempo para o código acabou. Entre de novo.";

#[laravel::input]
#[validate(anyone)]
pub struct Challenge {
    #[validate(required.message("Informe o código."))]
    pub code: String,
}

/// Who answers the challenge: the `User` who passed the password through Funnel, or a signed-in `User` whose session
/// has not passed the code yet.
struct Responder {
    user: User,
    signed_in: bool,
}

async fn responder(auth: &Auth<User>, session: &Session) -> laravel::Result<Option<Responder>> {
    if let Some(pending) = session.get::<PendingLogin>(PENDING_LOGIN) {
        let user = User::find(pending.user_id).await?;

        return Ok(user.map(|user| Responder { user, signed_in: false }));
    }
    let Some(user) = auth.user().await? else {
        return Ok(None);
    };

    Ok((session.get::<i64>(VERIFIED) != Some(user.id)).then_some(Responder { user, signed_in: true }))
}

pub async fn create(auth: Auth<User>, session: Session) -> laravel::Result<Response> {
    let Some(Responder { user, signed_in }) = responder(&auth, &session).await? else {
        let verified = auth.user().await?.is_some();

        return Ok(match verified {
            true => Redirect::intended(home::show, ()).into_response(),
            false => Redirect::to("/login").into_response(),
        });
    };
    let needs_enrollment = !totp::is_active_for(&user).await?;

    Ok(inertia::render(
        "auth/TwoFactor",
        props! { signed_in => signed_in, needs_enrollment => needs_enrollment },
    )
    .into_response())
}

pub async fn store(auth: Auth<User>, session: Session, form: ValidRequest<Challenge>) -> laravel::Result<Redirect> {
    let Some(Responder { user, .. }) = responder(&auth, &session).await? else {
        return Ok(Redirect::to("/login"));
    };
    rate_limit::attempt(&format!("two-factor:{}", user.id), Limit::per_minute(5)).await??;

    let pending = session.get::<PendingLogin>(PENDING_LOGIN);
    if pending
        .as_ref()
        .is_some_and(|pending| pending.expired(laravel::now().timestamp().as_second()))
    {
        session.forget(PENDING_LOGIN);

        return Ok(Redirect::to("/login").with("status", EXPIRED));
    }
    totp::verify(&user, &form.code).await.map_err(|error| match error {
        TotpError::Database(error) => error,
        refused => InvalidInput::new().with("code", refused.to_string()).into(),
    })?;
    if let Some(pending) = pending {
        session.forget(PENDING_LOGIN);
        auth.login(&user).remember(pending.remember).await?;
    }
    session.put(VERIFIED, user.id);

    Ok(Redirect::intended(home::show, ()))
}
