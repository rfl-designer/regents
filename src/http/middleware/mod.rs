mod handle_inertia_requests;
mod locale;
mod tailscale;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use locale::localize;
pub use tailscale::{guard_funnel, recognize_tailscale_user, require_verified_session};

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
