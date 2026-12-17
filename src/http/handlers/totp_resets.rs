use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::actions::totp::{self, PendingReset, RESET, VERIFIED};
use crate::http::handlers::home;
use crate::http::handlers::two_factor_challenges::Challenge;
use crate::models::{TotpResetToken, User};
use crate::support::tokens::token_hash;

const EXPIRED: &str = "O tempo para o código acabou. Digite a senha de novo.";

#[laravel::input]
#[validate(anyone)]
pub struct Reset {
    #[validate(required)]
    pub password: Password,
}

pub async fn show(session: Session, Params(token): Params<String>) -> laravel::Result<Page> {
    let Some((_, user)) = redeemable(&token).await? else {
        return Ok(invalid());
    };
    let pending = session.get::<PendingReset>(RESET).filter(|pending| {
        pending.is_for(&token)
            && pending.holds_password_of(&user)
            && !pending.expired(laravel::now().timestamp().as_second())
    });

    Ok(match pending {
        Some(pending) => inertia::render(
            "totp_reset/Show",
            props! { name => user.name, enrollment => pending.enrollment(&user.email)? },
        )
        .encrypt_history(true),
        None => inertia::render("totp_reset/Show", props! { name => user.name }),
    })
}

/// The password only opens the TOTP step: `update` signs in after the code.
pub async fn store(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    form: ValidRequest<Reset>,
) -> laravel::Result<Response> {
    rate_limit::attempt(&format!("totp-reset:{}", token_hash(&token)), Limit::per_minute(5)).await??;
    let Some((_, user)) = redeemable(&token).await? else {
        return Ok(invalid().into_response());
    };
    // The returned `User` has the hash that matched, which `validate` may have just replaced.
    let Some(user) = auth.validate(&user.email, &form.password).await? else {
        return Err(InvalidInput::new().with("password", "Senha inválida.").into());
    };
    session.put(RESET, PendingReset::start(&token, &user)?);

    Ok(Redirect::to(format!("/totp-reset/{token}")).into_response())
}

pub async fn update(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    form: ValidRequest<Challenge>,
) -> laravel::Result<Redirect> {
    let back = format!("/totp-reset/{token}");
    let Some(pending) = session
        .get::<PendingReset>(RESET)
        .filter(|pending| pending.is_for(&token))
    else {
        return Ok(Redirect::to(back));
    };
    if pending.expired(laravel::now().timestamp().as_second()) {
        session.forget(RESET);

        return Ok(Redirect::to(back).with("status", EXPIRED));
    }
    let Some((link, user)) = redeemable(&token).await? else {
        return Ok(Redirect::to(back));
    };
    if !pending.holds_password_of(&user) {
        session.forget(RESET);

        return Ok(Redirect::to(back));
    }
    let Some(confirmed) = pending.confirm(&form.code)? else {
        return Err(InvalidInput::new().with("code", "Código inválido.").into());
    };
    if !totp::redeem_reset(&link, &user, &confirmed).await? {
        return Ok(Redirect::to(back));
    }
    session.forget(RESET);
    auth.login(&user).remember(true).await?;
    session.put(VERIFIED, user.id);

    Ok(Redirect::intended(home::show, ()))
}

/// The link and its `User` while it still works: an unknown token answers 404.
async fn redeemable(token: &str) -> laravel::Result<Option<(TotpResetToken, User)>> {
    let link = TotpResetToken::query()
        .filter(TotpResetToken::token_hash.eq(token_hash(token)))
        .first()
        .await?
        .or_abort(404)?;
    let user = User::find_or_fail(link.user_id).await?;

    Ok(totp::can_redeem(&link, &user).await?.then_some((link, user)))
}

fn invalid() -> Page {
    inertia::render("totp_reset/Invalid", props! {})
}
