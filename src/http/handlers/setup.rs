use laravel::auth::Auth;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::setup::{SetupError, SetupInput, redeem_setup_token};
use crate::http::handlers::channels;
use crate::models::{Member, SetupToken, User, Workspace};
use crate::support::tokens::token_hash;

pub async fn show(Params(token): Params<String>) -> laravel::Result<Page> {
    let setup = SetupToken::query()
        .filter(SetupToken::token_hash.eq(token_hash(&token)))
        .first()
        .await?
        .or_abort(404)?;

    Ok(match setup.is_valid(laravel::now()) {
        true => inertia::render("setup/Show", props! {}),
        false => invalid(),
    })
}

pub async fn store(
    auth: Auth<User>,
    Params(token): Params<String>,
    Valid(form): Valid<SetupInput>,
) -> laravel::Result<Response> {
    let user = match redeem_setup_token(&token, form).await {
        Ok(user) => user,
        Err(SetupError::Unknown) => return Err(laravel::abort(404)),
        Err(SetupError::Invalid) => return Ok(invalid().into_response()),
        Err(SetupError::EmailTaken) => {
            return Err(InvalidInput::new().with("email", "Este e-mail já tem conta.").into());
        }
        Err(SetupError::Database(error)) => return Err(error),
    };
    auth.login(&user).remember(true).await?;

    let member = Member::query()
        .filter(Member::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let workspace = Workspace::find_or_fail(member.workspace_id).await?;
    let general = workspace.default_channel_id.or_abort(500)?;

    Ok(channels::redirect(workspace.id, general).into_response())
}

fn invalid() -> Page {
    inertia::render("setup/Invalid", props! {})
}
