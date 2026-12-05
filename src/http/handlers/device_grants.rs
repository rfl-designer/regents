use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::device_grants::{GrantError, create_grant, revoke_grant};
use crate::http::current_member::CurrentMember;
use crate::models::{Device, DeviceGrant};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreGrant {
    pub folders: Vec<String>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, device_id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreGrant>,
) -> laravel::Result<Redirect> {
    let device = own_device(&current, device_id).await?;
    match create_grant(&current.member, &device, &form.folders).await {
        Ok(_) => Ok(redirect(&current)),
        Err(GrantError::NotMember) => Err(laravel::abort(404)),
        Err(GrantError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with("folders", refusal.to_string()).into()),
    }
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, device_id, grant_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let device = own_device(&current, device_id).await?;
    let grant = DeviceGrant::query()
        .filter(
            DeviceGrant::id.eq(grant_id)
                & DeviceGrant::device_id.eq(device.id)
                & DeviceGrant::workspace_id.eq(current.workspace.id),
        )
        .first()
        .await?
        .or_abort(404)?;
    revoke_grant(&grant).await?;

    Ok(redirect(&current))
}

async fn own_device(current: &CurrentMember, id: i64) -> laravel::Result<Device> {
    Device::query()
        .filter(Device::id.eq(id) & Device::user_id.eq(current.user.id))
        .first()
        .await?
        .or_abort(404)
}

fn redirect(current: &CurrentMember) -> Redirect {
    Redirect::to(format!("/workspaces/{}/devices", current.workspace.id))
}
