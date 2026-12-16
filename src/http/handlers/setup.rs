use laravel::auth::Auth;
use laravel::hash;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::setup::{NewSetup, SetupError, SetupInput, redeem_setup_token};
use crate::actions::totp::{ConfirmedTotp, PENDING_SIGNUP, PendingSignup, VERIFIED, pending_signup};
use crate::http::handlers::channels;
use crate::models::{Member, SetupToken, User, Workspace};
use crate::support::tailscale::via_funnel;
use crate::support::tokens::token_hash;

const EMAIL_TAKEN: &str = "Este e-mail já tem conta.";

pub async fn show(session: Session, Params(token): Params<String>) -> laravel::Result<Page> {
    if !find(&token).await?.is_valid(laravel::now()) {
        return Ok(invalid());
    }

    Ok(match pending_signup(&session, &token) {
        // The secret on the page must not stay readable in the browser's history.
        Some(pending) => {
            inertia::render("setup/Show", props! { enrollment => pending.enrollment()? }).encrypt_history(true)
        }
        None => inertia::render("setup/Show", props! {}),
    })
}

/// Through Funnel the details only open the TOTP step: `setup_totps::store` creates the `User` after the code.
pub async fn store(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let form: SetupInput = request.validate().await?;
    if via_funnel(&request) {
        if !find(&token).await?.is_valid(laravel::now()) {
            return Ok(invalid().into_response());
        }
        if User::query()
            .filter(User::email.eq(form.email.trim().to_lowercase()))
            .exists()
            .await?
        {
            return Err(InvalidInput::new().with("email", EMAIL_TAKEN).into());
        }
        let pending = PendingSignup::start(
            &session,
            &token,
            form.name,
            &form.email,
            &form.password,
            Some(form.workspace_name),
        )
        .await?;
        session.put(PENDING_SIGNUP, pending);

        return Ok(Redirect::to(format!("/setup/{token}")).into_response());
    }
    let setup = NewSetup {
        name: form.name,
        email: form.email,
        password: hash::make(&form.password).await?,
        workspace_name: form.workspace_name,
    };

    complete(&auth, &session, &token, setup, None).await
}

/// Redeems the token, logs in with "remember me" and goes to the general Channel; the errors answer as the form does.
pub async fn complete(
    auth: &Auth<User>,
    session: &Session,
    token: &str,
    setup: NewSetup,
    totp: Option<ConfirmedTotp>,
) -> laravel::Result<Response> {
    let verified = totp.is_some();
    let user = match redeem_setup_token(token, setup, totp).await {
        Ok(user) => user,
        Err(SetupError::Unknown) => return Err(laravel::abort(404)),
        Err(SetupError::Invalid) => return Ok(invalid().into_response()),
        Err(SetupError::EmailTaken) => return Err(InvalidInput::new().with("email", EMAIL_TAKEN).into()),
        Err(SetupError::Database(error)) => return Err(error),
    };
    auth.login(&user).remember(true).await?;
    if verified {
        session.put(VERIFIED, user.id);
        // The back button must not bring back the page with the secret of the account just created.
        inertia::clear_history()?;
    }

    let member = Member::query()
        .filter(Member::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let workspace = Workspace::find_or_fail(member.workspace_id).await?;
    let general = workspace.default_channel_id.or_abort(500)?;

    Ok(channels::redirect(workspace.id, general).into_response())
}

async fn find(token: &str) -> laravel::Result<SetupToken> {
    SetupToken::query()
        .filter(SetupToken::token_hash.eq(token_hash(token)))
        .first()
        .await?
        .or_abort(404)
}

fn invalid() -> Page {
    inertia::render("setup/Invalid", props! {})
}
