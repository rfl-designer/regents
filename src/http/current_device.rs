use laravel::axum::extract::FromRequestParts;
use laravel::axum::http::header::AUTHORIZATION;
use laravel::axum::http::request::Parts;
use laravel::http::IntoResponse;
use laravel::prelude::*;
use serde_json::json;

use crate::models::{Device, DeviceState};
use crate::support::tokens::token_hash;

/// The `Device` that owns the `Authorization: Bearer` token. A missing, unknown or revoked token gets a 401.
pub struct CurrentDevice(pub Device);

impl<S: Send + Sync> FromRequestParts<S> for CurrentDevice {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _state: &S) -> Result<Self, Self::Rejection> {
        let token = parts
            .headers
            .get(AUTHORIZATION)
            .and_then(|value| value.to_str().ok())
            .and_then(|value| value.strip_prefix("Bearer "));
        let invalid = || (StatusCode::UNAUTHORIZED, Json(json!({ "error": "token inválido" }))).into_response();
        let Some(token) = token else {
            return Err(invalid());
        };

        let device = Device::query()
            .filter(Device::token_hash.eq(token_hash(token)) & Device::state.ne(DeviceState::Revoked))
            .first()
            .await;

        match device {
            Ok(device) => device.map(Self).ok_or_else(invalid),
            Err(error) => Err(error.into_response()),
        }
    }
}
