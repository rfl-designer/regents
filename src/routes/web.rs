use laravel::auth::Authenticate;
use laravel::prelude::*;

use crate::http::handlers::messages;
use crate::http::handlers::setup;
use crate::http::handlers::{channels, home, memberships, sessions, streams, workspaces};
use crate::http::handlers::{read_markers, unread_marks};

pub fn routes(route: &mut Router) {
    route.get("/login", sessions::create);
    route.post("/login", sessions::store);
    route.get("/setup/{token}", setup::show);
    route.post("/setup/{token}", setup::store);

    route.middleware(Authenticate).group(|route| {
        route.get("/", home::show);
        route.delete("/logout", sessions::destroy);

        route.get("/workspaces/create", workspaces::create);
        route.post("/workspaces", workspaces::store);
        route.get("/workspaces/{workspace}", workspaces::show);
        route.get("/workspaces/{workspace}/stream", streams::show);
        route.get("/workspaces/{workspace}/membership", memberships::show);
        route.get("/workspaces/{workspace}/channels/{channel}", channels::show);
        route.get("/workspaces/{workspace}/channels/{channel}/messages", messages::index);
        route.post("/workspaces/{workspace}/channels/{channel}/messages", messages::store);
        route.put(
            "/workspaces/{workspace}/channels/{channel}/read-marker",
            read_markers::update,
        );
        route.post("/workspaces/{workspace}/channels/{channel}/unread", unread_marks::store);
    });

    route.fallback(async || laravel::abort(404));
}
