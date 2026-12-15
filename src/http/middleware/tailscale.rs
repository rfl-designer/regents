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
    laravel::abort_if(refuses(via_funnel(&request), public_access, request.path()), 403)?;

    Ok(next.run(request).await)
}

fn refuses(via_funnel: bool, public_access: bool, path: &str) -> bool {
    via_funnel && (!public_access || for_a_device(path))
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

#[cfg(test)]
mod tests {
    use super::refuses;

    const DEVICE: [&str; 7] = [
        "/api/device",
        "/api/device/",
        "/api/device/pairings",
        "/api/device/pairings/token",
        "/api/device/channel",
        "/device/install.sh",
        "/device/install.sh/",
    ];
    const OTHER: [&str; 9] = [
        "/",
        "/login",
        "/up",
        "/devices/pair",
        "/devices/pair/ABCD2345",
        "/device/install",
        "/device/install.sh.bak",
        "/api/user",
        "/setup/token",
    ];

    fn every_path() -> impl Iterator<Item = &'static str> {
        DEVICE.into_iter().chain(OTHER)
    }

    #[test]
    fn the_tailnet_is_never_refused() {
        for public_access in [false, true] {
            for path in every_path() {
                assert!(!refuses(false, public_access, path), "{path}");
            }
        }
    }

    #[test]
    fn without_public_access_funnel_is_refused_everywhere() {
        for path in every_path() {
            assert!(refuses(true, false, path), "{path}");
        }
    }

    #[test]
    fn with_public_access_funnel_is_refused_only_on_device_paths() {
        for path in DEVICE {
            assert!(refuses(true, true, path), "{path}");
        }
        for path in OTHER {
            assert!(!refuses(true, true, path), "{path}");
        }
    }
}
