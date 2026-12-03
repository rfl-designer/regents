use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::http::handlers::{home, sessions};

pub fn routes(route: &mut Router) {
    route.get("/login", sessions::create);
    route.post("/login", sessions::store);

    route.middleware(Authenticate).group(|route| {
        route.get("/", home::show);
        route.delete("/logout", sessions::destroy);
    });

    route.fallback(async || laravel::abort(404));
}
