use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};

use crate::models::User;
use crate::support::tailscale::login_of;

/// Regents is private to the Tailnet: what comes from the public internet through Funnel is refused before any route.
#[middleware]
pub async fn refuse_funnel(request: Request, next: Next) -> laravel::Result<Response> {
    laravel::abort_if(request.headers().contains_key("tailscale-funnel-request"), 403)?;

    Ok(next.run(request).await)
}

/// A request whose Tailscale login is linked to a `User` is that `User`'s: the session of anyone else ends. A login with
/// no link changes nothing, and never creates a `User`.
#[middleware]
pub async fn recognize_tailscale_user(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    if let Some(login) = login_of(&request)
        && let Some(linked) = User::query().filter(User::tailscale_login.eq(&login)).first().await?
    {
        let current = auth.id().await?;
        if current != Some(linked.id) {
            if current.is_some() {
                auth.logout().await?;
            }
            auth.login(&linked).await?;
        }
    }

    Ok(next.run(request).await)
}
