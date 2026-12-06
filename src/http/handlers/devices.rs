use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use regents_protocol::inventory::Inventory;
use serde::Serialize;

use crate::actions::devices::revoke_device;
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{Device, DevicePlatform, DeviceState};

#[laravel::input]
#[validate(authenticated)]
pub struct RenameDevice {
    #[validate(
        required.message("Informe o nome do Device."),
        max_length(80).message("O nome tem no máximo 80 caracteres."),
    )]
    pub name: String,
}

#[derive(Serialize)]
struct DeviceCard {
    id: i64,
    name: String,
    platform: DevicePlatform,
    state: DeviceState,
    outdated: bool,
    daemon_version: Option<String>,
    last_connected_at: Option<Timestamp>,
    inventory: Option<Inventory>,
    roots: Vec<String>,
}

impl From<Device> for DeviceCard {
    fn from(device: Device) -> Self {
        Self {
            id: device.id,
            name: device.name,
            platform: device.platform,
            state: device.state,
            outdated: device.outdated,
            daemon_version: device.daemon_version,
            last_connected_at: device.last_connected_at,
            inventory: device.inventory.map(|inventory| inventory.0),
            roots: device.roots.0,
        }
    }
}

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    let mut devices = Device::query()
        .filter(Device::user_id.eq(current.user.id))
        .order_by(Device::id)
        .get()
        .await?;
    devices.sort_by_key(|device| device.state == DeviceState::Revoked);
    let devices: Vec<DeviceCard> = devices.into_iter().map(Into::into).collect();

    Ok(inertia::render(
        "devices/Index",
        props! {
            shell => shell_props(&current).await?,
            pair_command => format!("regents-device pair {}", laravel::config().app.url),
            devices => devices,
        },
    ))
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<RenameDevice>,
) -> laravel::Result<Redirect> {
    let mut device = own_device(&current, id).await?;
    laravel::model::update!(device { name: form.name }).await?;

    Ok(redirect(&current))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let device = own_device(&current, id).await?;
    revoke_device(&device).await?;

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
