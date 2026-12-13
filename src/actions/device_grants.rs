use laravel::db::{self, AnyTransaction, Json};
use laravel::model::{create, update};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::actions::agents::{pause_agents, unbind_maestros};
use crate::actions::approvals;
use crate::actions::audit_events::{self, Actor, Subject};
use crate::actions::runs::{dispatch, stop_for_revocation, stop_in_daemons};
use crate::models::{
    AuditAction, AuditSubject, AutonomyLevel, Device, DeviceGrant, DeviceState, Member, Run, User, Workspace,
};
use crate::support::paths::{contains, normalize_absolute};

const MAX_FOLDERS: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum GrantError {
    #[error("Este Device foi revogado.")]
    DeviceRevoked,
    #[error("Defina um DeviceRoot na máquina com regents-device roots add <pasta>.")]
    NoRoots,
    #[error("Use de 1 a 20 pastas.")]
    TooMany,
    #[error("Caminho inválido: {0}")]
    Invalid(String),
    #[error("{0} está fora dos DeviceRoots do Device.")]
    OutsideRoots(String),
    #[error("{0} está repetida.")]
    Repeated(String),
    #[error("O dono do Device deixou o Workspace.")]
    NotMember,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for GrantError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// Locks the `Workspace` and then the `Device`: the insert takes a key share on both, and `remove_member` and
/// `revoke_device` hold them in this order.
pub async fn create_grant(
    actor: &User,
    member: &Member,
    device: &Device,
    folders: &[String],
    autonomy_cap: AutonomyLevel,
    approvals_locked: bool,
    run_cap: Option<i32>,
) -> Result<DeviceGrant, GrantError> {
    db::transaction(async |_| {
        lock_workspace(member.workspace_id).await?;
        let device = lock_device(device.id).await?;
        let active = Member::query()
            .filter(Member::id.eq(member.id) & Member::removed_at.is_null())
            .exists()
            .await?;
        if !active {
            return Ok(Err(GrantError::NotMember));
        }
        let folders = match checked_folders(&device, folders) {
            Ok(folders) => folders,
            Err(refusal) => return Ok(Err(refusal)),
        };
        let grant = create!(DeviceGrant {
            device_id: device.id,
            workspace_id: member.workspace_id,
            folders: Json(folders),
            autonomy_cap: autonomy_cap,
            approvals_locked: approvals_locked,
            run_cap: run_cap,
        })
        .await?;
        audit_events::created(
            actor,
            Subject::new(
                Some(grant.workspace_id),
                AuditSubject::DeviceGrant,
                grant.id,
                &device.name,
            ),
            grant_fields(&grant),
        )
        .await?;

        Ok(Ok(grant))
    })
    .await?
}

/// Locks the `Device` and then the grant, as `create_agent` and `update_agent` do, so a new cap and a new level never
/// cross. A grant that is revoked, or gone, is a 404.
pub async fn update_grant(
    actor: &User,
    grant: &DeviceGrant,
    autonomy_cap: AutonomyLevel,
    approvals_locked: bool,
    run_cap: Option<i32>,
) -> laravel::Result<DeviceGrant> {
    let updated = db::transaction(async |_| {
        let device = lock_device(grant.device_id).await?;
        let mut current = DeviceGrant::query()
            .filter(DeviceGrant::id.eq(grant.id) & DeviceGrant::revoked_at.is_null())
            .lock_for_update()
            .first()
            .await?
            .or_abort(404)?;
        let lock_changed = current.approvals_locked != approvals_locked;
        let before = grant_fields(&current);
        update!(current {
            autonomy_cap: autonomy_cap,
            approvals_locked: approvals_locked,
            run_cap: run_cap,
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::DeviceGrant,
                current.id,
                &device.name,
            ),
            AuditAction::Updated,
            before,
            grant_fields(&current),
        )
        .await?;
        if lock_changed {
            approvals::republish(current.id).await?;
        }

        Ok(current)
    })
    .await?;
    dispatch(updated.device_id).await?;

    Ok(updated)
}

fn checked_folders(device: &Device, folders: &[String]) -> Result<Vec<String>, GrantError> {
    if device.state == DeviceState::Revoked {
        return Err(GrantError::DeviceRevoked);
    }
    if device.roots.0.is_empty() {
        return Err(GrantError::NoRoots);
    }
    if folders.is_empty() || folders.len() > MAX_FOLDERS {
        return Err(GrantError::TooMany);
    }

    let mut checked: Vec<String> = Vec::with_capacity(folders.len());
    for raw in folders {
        let folder = normalize_absolute(raw).ok_or_else(|| GrantError::Invalid(raw.clone()))?;
        if !device.roots.0.iter().any(|root| contains(root, &folder)) {
            return Err(GrantError::OutsideRoots(folder));
        }
        if checked.contains(&folder) {
            return Err(GrantError::Repeated(folder));
        }
        checked.push(folder);
    }

    Ok(checked)
}

pub async fn revoke_grant(actor: &User, grant: &DeviceGrant) -> laravel::Result<()> {
    db::transaction(async |tx| {
        lock_device(grant.device_id).await?;
        let grant = DeviceGrant::find_or_fail(grant.id).await?;

        let running = revoke_grants(tx, actor, &[grant]).await?;

        stop_in_daemons(tx, &running).await
    })
    .await
}

/// The caller holds the lock of each grant's `Device`. A grant that is already revoked keeps its `revoked_at`. Returns the
/// `Run`s that were `Running`: the caller tells the daemon, unless it is dropping the whole `Device`.
pub(crate) async fn revoke_grants(
    tx: &mut AnyTransaction<'_>,
    actor: impl Into<Actor<'_>>,
    grants: &[DeviceGrant],
) -> laravel::Result<Vec<Run>> {
    let actor = actor.into();
    let ids: Vec<i64> = grants.iter().map(|grant| grant.id).collect();
    update!(DeviceGrant::query().filter(DeviceGrant::id.is_in(&ids) & DeviceGrant::revoked_at.is_null()) {
        revoked_at: laravel::now(),
    })
    .await?;
    for grant in grants.iter().filter(|grant| grant.revoked_at.is_none()) {
        let device = Device::find_or_fail(grant.device_id).await?;
        let mut revoked = grant.clone();
        revoked.revoked_at = Some(laravel::now().timestamp());
        audit_events::changed(
            actor,
            Subject::new(
                Some(grant.workspace_id),
                AuditSubject::DeviceGrant,
                grant.id,
                &device.name,
            ),
            AuditAction::Revoked,
            grant_fields(grant),
            grant_fields(&revoked),
        )
        .await?;
    }

    let mut stopped = pause_agents(tx, &ids).await?;
    stopped.extend(unbind_maestros(tx, actor, &ids).await?);

    stop_for_revocation(&stopped, &ids).await
}

/// Runs inside the removal of `member`, after `remove_member` locked the `Workspace`.
pub(crate) async fn revoke_member_grants(
    tx: &mut AnyTransaction<'_>,
    actor: &User,
    member: &Member,
) -> laravel::Result<()> {
    let granted: Vec<i64> = DeviceGrant::query()
        .filter(DeviceGrant::workspace_id.eq(member.workspace_id) & DeviceGrant::revoked_at.is_null())
        .get()
        .await?
        .into_iter()
        .map(|grant| grant.device_id)
        .collect();
    let devices = Device::query()
        .filter(Device::user_id.eq(member.user_id) & Device::id.is_in(&granted))
        .order_by(Device::id)
        .lock_for_update()
        .get()
        .await?;
    let device_ids: Vec<i64> = devices.iter().map(|device| device.id).collect();
    let grants = DeviceGrant::query()
        .filter(
            DeviceGrant::workspace_id.eq(member.workspace_id)
                & DeviceGrant::device_id.is_in(&device_ids)
                & DeviceGrant::revoked_at.is_null(),
        )
        .get()
        .await?;

    let running = revoke_grants(tx, actor, &grants).await?;

    stop_in_daemons(tx, &running).await
}

/// The fields of a grant that an `AuditEvent` records. `revoked` tells whether the grant was revoked.
pub(crate) fn grant_fields(grant: &DeviceGrant) -> Value {
    json!({
        "folders": grant.folders.0,
        "autonomy_cap": grant.autonomy_cap,
        "approvals_locked": grant.approvals_locked,
        "run_cap": grant.run_cap,
        "revoked": grant.revoked_at.is_some(),
    })
}

/// The `Workspace`s where the `Device` has an active grant.
pub async fn active_workspace_ids(device_id: i64) -> laravel::Result<Vec<i64>> {
    Ok(workspace_ids(&active_grants(device_id).await?))
}

pub(crate) fn workspace_ids(grants: &[DeviceGrant]) -> Vec<i64> {
    let mut ids: Vec<i64> = grants.iter().map(|grant| grant.workspace_id).collect();
    ids.sort_unstable();
    ids.dedup();

    ids
}

pub(crate) async fn active_grants(device_id: i64) -> laravel::Result<Vec<DeviceGrant>> {
    DeviceGrant::query()
        .filter(DeviceGrant::device_id.eq(device_id) & DeviceGrant::revoked_at.is_null())
        .order_by(DeviceGrant::id)
        .get()
        .await
}

pub(crate) async fn lock_workspace(id: i64) -> laravel::Result<Workspace> {
    Workspace::query()
        .filter(Workspace::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}

pub(crate) async fn lock_device(id: i64) -> laravel::Result<Device> {
    Device::query()
        .filter(Device::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}
