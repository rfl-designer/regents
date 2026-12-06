use laravel::http::middleware::Throttle;
use laravel::prelude::*;
use serde_json::json;

use crate::http::handlers::{device_channels, device_pairing_tokens, device_pairings, paired_devices};

pub fn routes(route: &mut Router) {
    route.get("/version", async || Json(json!({ "laravel": laravel::VERSION })));

    route
        .post("/device/pairings", device_pairings::store)
        .middleware(Throttle::per_minute(10).bucket("device-pairings"));
    route.post("/device/pairings/token", device_pairing_tokens::store);
    route.delete("/device", paired_devices::destroy);
    route.get("/device/channel", device_channels::show);
}
