use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use regents_protocol::inventory::Inventory;
use serde::Serialize;
use serde_json::json;

use crate::actions::budgets;
use crate::actions::devices::{rename_device, revoke_device};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::device_installers;
use crate::http::shell::shell_props;
use crate::models::{Agent, AutonomyLevel, BudgetUsage, Device, DeviceGrant, DevicePlatform, DeviceState};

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
    grants: Vec<GrantCard>,
}

#[derive(Serialize)]
struct GrantCard {
    id: i64,
    folders: Vec<String>,
    autonomy_cap: AutonomyLevel,
    approvals_locked: bool,
    run_cap: Option<i32>,
    budget: Option<BudgetUsage>,
    agents: Vec<GrantAgent>,
}

#[derive(Serialize)]
struct GrantAgent {
    id: i64,
    name: String,
    autonomy: AutonomyLevel,
}

impl DeviceCard {
    fn new(device: Device, grants: Vec<GrantCard>) -> Self {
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
            grants,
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
    let grants = DeviceGrant::query()
        .filter(
            DeviceGrant::workspace_id.eq(current.workspace.id)
                & DeviceGrant::revoked_at.is_null()
                & DeviceGrant::device_id.is_in(devices.iter().map(|device| device.id).collect::<Vec<_>>()),
        )
        .order_by(DeviceGrant::id)
        .get()
        .await?;
    let agents = Agent::query()
        .filter(
            Agent::device_grant_id.is_in(grants.iter().map(|grant| grant.id).collect::<Vec<_>>())
                & Agent::paused_at.is_null()
                & Agent::active(),
        )
        .order_by(Agent::name)
        .get()
        .await?;
    let mut budgets = HashMap::new();
    for grant in &grants {
        budgets.insert(grant.id, budgets::of_grant(grant, &current.workspace.timezone).await?);
    }
    let devices: Vec<DeviceCard> = devices
        .into_iter()
        .map(|device| {
            let grants = grants
                .iter()
                .filter(|grant| grant.device_id == device.id)
                .map(|grant| GrantCard {
                    id: grant.id,
                    folders: grant.folders.0.clone(),
                    autonomy_cap: grant.autonomy_cap,
                    approvals_locked: grant.approvals_locked,
                    run_cap: grant.run_cap,
                    budget: budgets.remove(&grant.id).flatten(),
                    agents: agents
                        .iter()
                        .filter(|agent| agent.device_grant_id == Some(grant.id))
                        .map(|agent| GrantAgent {
                            id: agent.id,
                            name: agent.name.clone(),
                            autonomy: agent.autonomy,
                        })
                        .collect(),
                })
                .collect();

            DeviceCard::new(device, grants)
        })
        .collect();

    Ok(inertia::render(
        "devices/Index",
        props! {
            shell => shell_props(&current).await?,
            pair_command => device_installers::command(),
            devices => devices,
        },
    ))
}

/// The page of a `Device` of its owner: the name and the state, and the tabs that show its `Run`s and its history.
pub async fn show(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Page> {
    let device = own_device(&current, id).await?;

    Ok(inertia::render(
        "devices/Show",
        props! {
            shell => shell_props(&current).await?,
            device => json!({ "id": device.id, "name": device.name, "state": device.state }),
        },
    ))
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<RenameDevice>,
) -> laravel::Result<Redirect> {
    let device = own_device(&current, id).await?;
    rename_device(&current.user, &device, form.name).await?;

    Ok(redirect(&current))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let device = own_device(&current, id).await?;
    revoke_device(&device).await?;

    Ok(redirect(&current))
}

pub async fn own_device(current: &CurrentMember, id: i64) -> laravel::Result<Device> {
    Device::query()
        .filter(Device::id.eq(id) & Device::user_id.eq(current.user.id))
        .first()
        .await?
        .or_abort(404)
}

fn redirect(current: &CurrentMember) -> Redirect {
    Redirect::to(format!("/workspaces/{}/devices", current.workspace.id))
}
