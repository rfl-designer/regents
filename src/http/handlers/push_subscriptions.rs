use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel::prelude::*;
use serde_json::json;

use crate::actions::push_notifications::{subscribe, subscriptions_of};
use crate::jobs::PushConfirmation;
use crate::models::{PushSubscription, User};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreSubscription {
    #[validate(required, max_length(2000))]
    pub endpoint: String,
    #[validate(required, max_length(200))]
    pub p256dh: String,
    #[validate(required, max_length(100))]
    pub auth: String,
    #[validate(max_length(120))]
    pub browser: Option<String>,
}

pub fn shown(subscription: &PushSubscription) -> serde_json::Value {
    json!({
        "id": subscription.id,
        "browser": subscription.browser,
        "created_at": subscription.created_at,
        "last_success_at": subscription.last_success_at,
    })
}

/// The server posts to the endpoint, so only the push services of the browsers count: any other host would let a
/// `User` aim the server at its own network.
fn is_push_service(endpoint: &str) -> bool {
    let Ok(url) = url::Url::parse(endpoint) else {
        return false;
    };
    let Some(host) = url.host_str() else {
        return false;
    };
    let known = host == "fcm.googleapis.com"
        || [".push.services.mozilla.com", ".push.apple.com", ".notify.windows.com"]
            .iter()
            .any(|suffix| host.ends_with(suffix));

    url.scheme() == "https" && url.port().is_none() && url.username().is_empty() && known
}

pub async fn index(Authenticated(user): Authenticated<User>) -> laravel::Result<Response> {
    let subscriptions: Vec<_> = subscriptions_of(user.id).await?.iter().map(shown).collect();

    Ok(Json(json!({ "subscriptions": subscriptions })).into_response())
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreSubscription>,
) -> laravel::Result<Response> {
    let keys_fit = URL_SAFE_NO_PAD
        .decode(&form.p256dh)
        .is_ok_and(|key| key.len() == 65 && key[0] == 4)
        && URL_SAFE_NO_PAD.decode(&form.auth).is_ok_and(|auth| auth.len() == 16);
    laravel::abort_unless(keys_fit && is_push_service(&form.endpoint), 422)?;

    let browser = form.browser.as_deref().unwrap_or("Navegador");
    // The shell sends the subscription again on every load: only a browser new to this `User` gets the confirmation.
    let known = PushSubscription::query()
        .filter(PushSubscription::endpoint.eq(form.endpoint.as_str()) & PushSubscription::user_id.eq(user.id))
        .exists()
        .await?;
    let subscription = subscribe(&user, &form.endpoint, &form.p256dh, &form.auth, browser).await?;
    if !known {
        PushConfirmation {
            subscription_id: subscription.id,
        }
        .dispatch()
        .await?;
    }

    Ok((
        StatusCode::CREATED,
        Json(json!({ "subscription": shown(&subscription) })),
    )
        .into_response())
}

/// The browser of the `User` leaves the list; another `User`'s browser answers 404, as if it did not exist.
pub async fn destroy(
    Authenticated(user): Authenticated<User>,
    Params(subscription_id): Params<i64>,
) -> laravel::Result<StatusCode> {
    let subscription = PushSubscription::query()
        .filter(PushSubscription::id.eq(subscription_id) & PushSubscription::user_id.eq(user.id))
        .first()
        .await?
        .or_abort(404)?;
    subscription.delete().await?;

    Ok(StatusCode::NO_CONTENT)
}
