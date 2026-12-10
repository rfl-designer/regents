use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::device_grants::{GrantError, create_grant, revoke_grant, update_grant};
use crate::http::current_member::CurrentMember;
use crate::models::{AutonomyLevel, Device, DeviceGrant};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreGrant {
    pub folders: Vec<String>,
    pub autonomy_cap: Option<AutonomyLevel>,
    pub approvals_locked: Option<bool>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, device_id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreGrant>,
) -> laravel::Result<Redirect> {
    let device = own_device(&current, device_id).await?;
    match create_grant(
        &current.user,
        &current.member,
        &device,
        &form.folders,
        form.autonomy_cap.unwrap_or(AutonomyLevel::EditsAllowed),
        form.approvals_locked.unwrap_or(true),
    )
    .await
    {
        Ok(_) => Ok(redirect(&current)),
        Err(GrantError::NotMember) => Err(laravel::abort(404)),
        Err(GrantError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with("folders", refusal.to_string()).into()),
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateGrant {
    pub autonomy_cap: AutonomyLevel,
    pub approvals_locked: bool,
}

pub async fn update(
    current: CurrentMember,
    Params((_, device_id, grant_id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<UpdateGrant>,
) -> laravel::Result<Redirect> {
    let grant = own_grant(&current, device_id, grant_id).await?;
    update_grant(&current.user, &grant, form.autonomy_cap, form.approvals_locked).await?;

    Ok(redirect(&current))
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, device_id, grant_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let grant = own_grant(&current, device_id, grant_id).await?;
    revoke_grant(&current.user, &grant).await?;

    Ok(redirect(&current))
}

async fn own_grant(current: &CurrentMember, device_id: i64, grant_id: i64) -> laravel::Result<DeviceGrant> {
    let device = own_device(current, device_id).await?;

    DeviceGrant::query()
        .filter(
            DeviceGrant::id.eq(grant_id)
                & DeviceGrant::device_id.eq(device.id)
                & DeviceGrant::workspace_id.eq(current.workspace.id),
        )
        .first()
        .await?
        .or_abort(404)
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
