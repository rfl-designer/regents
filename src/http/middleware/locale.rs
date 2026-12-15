use laravel::auth::Auth;
use laravel::axum::body::{Body, to_bytes};
use laravel::axum::http::header::CONTENT_LENGTH;
use laravel::axum::http::{self, StatusCode};
use laravel::http::{Next, Request, Response, middleware};
use laravel::inertia;
use laravel::model::update;
use serde_json::Value;

use crate::models::{Locale, User};
use crate::support::i18n::{from_accept_language, tr_value};

/// The language of whoever reads this request: the choice of the `User`; else the browser's; else Portuguese. The first
/// request of a `User` who has not chosen, and the sign-up that makes one, save the browser's language. The validation
/// errors and the flash notices that the last request left in the session are written in Portuguese: this one reads them
/// in that language. The page gets the language as `locale`.
#[middleware]
pub async fn localize(auth: Auth<User>, request: Request, next: Next) -> laravel::Result<Response> {
    let browser = request.header("accept-language").and_then(from_accept_language);
    let locale = match auth.user().await? {
        Some(user) => match user.locale {
            Some(chosen) => chosen,
            None => {
                remember(user, browser).await?;
                browser.unwrap_or_default()
            }
        },
        None => browser.unwrap_or_default(),
    };

    if locale != Locale::PtBr
        && let Ok(session) = request.session()
    {
        for key in ["errors", "status", "inertia.errors", "inertia.flash_data"] {
            if let Some(mut notices) = session.get::<Value>(key) {
                tr_value(locale, &mut notices);
                session.put(key, notices);
            }
        }
    }
    inertia::share("locale", locale.tag())?;
    let response = next.run(request).await;
    let response = match locale {
        Locale::PtBr => response,
        Locale::En => translated_errors(response).await,
    };

    // A sign-up logs the new `User` in during the request: its first language is the browser's too.
    if let Some(user) = auth.user().await?.filter(|user| user.locale.is_none()) {
        remember(user, browser).await?;
    }

    Ok(response)
}

async fn remember(mut user: User, browser: Option<Locale>) -> laravel::Result<()> {
    if let Some(browser) = browser {
        update!(user { locale: browser }).await?;
    }

    Ok(())
}

/// A `422` that answers with JSON (a request that expects it, with no session to carry the errors) holds the messages
/// of the validation in Portuguese, and a `403` or `409` the reason of a refusal: they leave in English.
async fn translated_errors(response: Response) -> Response {
    let (mut parts, body) = response.into_http().into_parts();
    if !TRANSLATED.contains(&parts.status) {
        return Response::new(http::Response::from_parts(parts, body));
    }
    let Ok(bytes) = to_bytes(body, LIMIT).await else {
        return Response::new((StatusCode::INTERNAL_SERVER_ERROR, "Internal Server Error"));
    };
    let body = match serde_json::from_slice::<Value>(&bytes) {
        Ok(mut json) => {
            tr_value(Locale::En, &mut json);
            parts.headers.remove(CONTENT_LENGTH);
            Body::from(json.to_string())
        }
        Err(_) => Body::from(bytes),
    };

    Response::new(http::Response::from_parts(parts, body))
}

const TRANSLATED: [StatusCode; 3] = [
    StatusCode::UNPROCESSABLE_ENTITY,
    StatusCode::FORBIDDEN,
    StatusCode::CONFLICT,
];

const LIMIT: usize = 1024 * 1024;
