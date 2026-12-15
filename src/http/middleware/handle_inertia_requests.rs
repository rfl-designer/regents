use laravel::inertia::{self, Props, props};
use laravel::prelude::*;

pub struct HandleInertiaRequests;

impl inertia::Middleware for HandleInertiaRequests {
    async fn share(&self, request: &Request) -> laravel::Result<Props> {
        let session = request.session().ok().cloned();

        Ok(props! {
            name => laravel::config().app.name.clone(),
            // Lazy: `localize` runs after this and translates what the session holds.
            status => inertia::lazy(move || async move { session.and_then(|session| session.get::<String>("status")) }),
        })
    }

    fn error_page(&self) -> Option<&str> {
        Some("Error")
    }
}
