use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::current_member::CurrentMember;

#[laravel::query]
pub struct Probe {
    pub channel: Option<i64>,
    pub thread: Option<i64>,
}

/// After a reconnection, tells the tab whether its open `Channel` is still visible.
pub async fn show(current: CurrentMember, Query(probe): Query<Probe>) -> laravel::Result<Json<Value>> {
    let channel_visible = match probe.channel {
        None => true,
        Some(id) => match current.visible_channel(id).await {
            Ok(_) => true,
            Err(error) if error.status() == StatusCode::NOT_FOUND => false,
            Err(error) => return Err(error),
        },
    };

    Ok(Json(json!({ "channel_visible": channel_visible })))
}
