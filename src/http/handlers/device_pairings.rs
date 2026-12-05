use laravel::prelude::*;
use regents_protocol::pairing::{PairingStarted, StartPairing};

use crate::actions::devices::start_pairing;
use crate::models::DevicePlatform;

#[laravel::input]
#[validate(anyone)]
pub struct NewPairing {
    #[validate(required, max_length(255))]
    pub hostname: String,
    pub platform: DevicePlatform,
    #[validate(required, max_length(40))]
    pub daemon_version: String,
}

pub async fn store(Valid(form): Valid<NewPairing>) -> laravel::Result<(StatusCode, Json<PairingStarted>)> {
    let started = start_pairing(&StartPairing {
        hostname: form.hostname,
        platform: form.platform.into(),
        daemon_version: form.daemon_version,
    })
    .await?;

    Ok((StatusCode::CREATED, Json(started)))
}
