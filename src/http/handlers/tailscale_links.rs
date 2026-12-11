use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::accounts::{link_tailscale, unlink_tailscale};
use crate::models::User;
use crate::support::tailscale::login_of;

/// Links the login of this connection, never one that the form names.
pub async fn store(Authenticated(user): Authenticated<User>, request: Request) -> laravel::Result<Redirect> {
    let Some(login) = login_of(&request) else {
        return Err(InvalidInput::new()
            .with("tailscale", "Esta conexão não trouxe um login Tailscale.")
            .into());
    };
    if !link_tailscale(&user, &login).await? {
        return Err(InvalidInput::new()
            .with("tailscale", "Este login Tailscale já está vinculado a outro User.")
            .into());
    }

    Ok(Redirect::back())
}

pub async fn destroy(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    unlink_tailscale(&user).await?;

    Ok(Redirect::back())
}
