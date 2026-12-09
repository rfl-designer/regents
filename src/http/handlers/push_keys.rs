use laravel::prelude::*;
use serde_json::json;

use crate::actions::push_notifications::vapid_key;
use crate::models::User;

/// The `applicationServerKey` the browser subscribes with.
pub async fn show(Authenticated(_user): Authenticated<User>) -> laravel::Result<Response> {
    Ok(Json(json!({ "key": vapid_key().await?.public_key() })).into_response())
}
