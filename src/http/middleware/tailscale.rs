use laravel::auth::Auth;
use laravel::http::{Next, Request, Response, middleware};

use crate::config::services::Tailscale;
use crate::models::User;
use crate::support::tailscale::{login_of, via_funnel};

/// What comes from the public internet through Funnel is refused before any route, unless the host switched PublicAccess
/// on. Even then a Device needs the Tailnet: its API and its install script refuse Funnel.
#[middleware]
pub async fn guard_funnel(request: Request, next: Next) -> laravel::Result<Response> {
    let public_access = laravel::config().section::<Tailscale>().public_access;
    laravel::abort_if(
        via_funnel(&request) && (!public_access || for_a_device(request.path())),
        403,
    )?;

    Ok(next.run(request).await)
}

/// The router also matches a path with a trailing slash, so the comparison ignores it.
fn for_a_device(path: &str) -> bool {
    path.starts_with("/api/device") || path.trim_end_matches('/') == "/device/install.sh"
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
