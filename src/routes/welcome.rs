//! Web routes while the `workspace` flag is off: the app as it was before M1 (#45)...

use laravel::prelude::*;

use crate::http::handlers::welcome;

pub fn routes(route: &mut Router) {
    route.get("/", welcome::show);

    route.fallback(async || laravel::abort(404));
}
