use laravel::prelude::*;

use crate::actions::devices::revoke_device;
use crate::http::current_device::CurrentDevice;

pub async fn destroy(CurrentDevice(device): CurrentDevice) -> laravel::Result<StatusCode> {
    revoke_device(&device).await?;

    Ok(StatusCode::NO_CONTENT)
}
