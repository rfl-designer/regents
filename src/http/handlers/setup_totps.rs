use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::setup::NewSetup;
use crate::actions::totp::{ConfirmedTotp, PENDING_SIGNUP, PendingSignup};
use crate::http::handlers::setup;
use crate::http::handlers::two_factor_challenges::Challenge;
use crate::models::User;
use crate::support::tokens::token_hash;

pub const EXPIRED: &str = "O tempo para o código acabou. Preencha os dados de novo.";

/// The code of the TOTP step of a setup through Funnel: only the right one creates the `User`, its TOTP and the
/// Workspace.
pub async fn store(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    form: ValidRequest<Challenge>,
) -> laravel::Result<Response> {
    let (pending, totp) = match confirmed(&session, &token, &form.code, &format!("/setup/{token}")).await? {
        Ok(confirmed) => confirmed,
        Err(answer) => return Ok(answer),
    };
    let new_setup = NewSetup {
        password: pending.password(),
        name: pending.name,
        email: pending.email,
        workspace_name: pending.workspace_name.unwrap_or_default(),
    };

    setup::complete(&auth, &session, &token, new_setup, Some(totp)).await
}

/// The sign-up of the link with `token` and the TOTP that `code` confirms. It ends the `PendingSignup` once the code
/// is right, so whatever the creation answers, the details are typed again. `Err` is the answer when there is nothing
/// to confirm: no details for this link, or details older than 900 s.
pub async fn confirmed(
    session: &Session,
    token: &str,
    code: &str,
    back: &str,
) -> laravel::Result<Result<(PendingSignup, ConfirmedTotp), Response>> {
    let Some(pending) = session
        .get::<PendingSignup>(PENDING_SIGNUP)
        .filter(|pending| pending.is_for(token))
    else {
        return Ok(Err(Redirect::to(back).into_response()));
    };
    if pending.expired(laravel::now().timestamp().as_second()) {
        session.forget(PENDING_SIGNUP);

        return Ok(Err(Redirect::to(back).with("status", EXPIRED).into_response()));
    }
    rate_limit::attempt(&format!("signup-totp:{}", token_hash(token)), Limit::per_minute(5)).await??;
    let Some(totp) = pending.confirm(code)? else {
        return Err(InvalidInput::new().with("code", "Código inválido.").into());
    };
    session.forget(PENDING_SIGNUP);

    Ok(Ok((pending, totp)))
}
