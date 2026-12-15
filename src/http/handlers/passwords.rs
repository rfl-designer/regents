use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use laravel::validation::{InvalidInput, ValidRequest};

use crate::models::User;
use crate::support::tailscale::login_of;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdatePassword {
    pub current_password: Option<Password>,
    #[validate(
        required.message("Informe a senha."),
        min_length(12).message("A senha tem no mínimo 12 caracteres."),
        max_length(128).message("A senha tem no máximo 128 caracteres."),
    )]
    pub password: Password,
}

/// The new password ends the sessions of the other devices. Whoever came in through their linked Tailscale login does not
/// need the old one.
pub async fn update(auth: Auth<User>, form: ValidRequest<UpdatePassword>) -> laravel::Result<Redirect> {
    let user = auth.user().await?.or_abort(401)?;
    let vouched = login_of(form.request()).is_some_and(|login| user.tailscale_login == Some(login));
    if !vouched {
        rate_limit::attempt(&format!("password:{}", user.id), Limit::per_minute(5)).await??;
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
    auth.update_password(&form.password).await?;

    Ok(Redirect::back())
}
