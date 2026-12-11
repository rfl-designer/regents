mod handle_inertia_requests;
mod locale;
mod tailscale;

use laravel::http::{Next, middleware};
use laravel::prelude::*;

pub use handle_inertia_requests::HandleInertiaRequests;
pub use locale::localize;
pub use tailscale::{recognize_tailscale_user, refuse_funnel};

#[middleware]
pub async fn example_middleware(request: Request, next: Next) -> Response {
    next.run(request).await
}
