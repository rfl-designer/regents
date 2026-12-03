//! Web routes while the `workspace` flag is off: the app as it was before M1 (#45)...

use laravel::http::{Next, middleware};
use laravel::prelude::*;

use crate::http::handlers::{sessions, welcome};

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    // The app refuses to boot when no route uses the login page, so it gets a route that always 404s...
    route.any("/login", sessions::create).middleware(not_found);

    route.fallback(async || laravel::abort(404));
}

#[middleware]
async fn not_found(_request: Request, _next: Next) -> laravel::Result<Response> {
    Err(laravel::abort(404))
}
