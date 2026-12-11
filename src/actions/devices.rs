use laravel::container::Inject;
use laravel::db;
use laravel::model::{create, update};
use laravel::prelude::*;
use regents_protocol::channel::ServerMessage;
use regents_protocol::pairing::{PairingStarted, StartPairing, TokenStatus};
use serde_json::{Value, json};

use crate::actions::audit_events::{self, Actor, Subject};
use crate::actions::device_grants::{active_grants, active_workspace_ids, revoke_grants, workspace_ids};
use crate::events::DeviceUpdated;
use crate::models::{
    AuditAction, AuditSubject, Device, DevicePlatform, DeviceState, Member, PairingRequest, PairingState, User,
};
use crate::services::device_hub::DeviceHub;
use crate::support::tokens::{format_user_code, normalize_user_code, token_hash, user_code};

const NAME_LIMIT: usize = 80;
const USER_CODE_ATTEMPTS: usize = 3;

#[derive(Debug, thiserror::Error)]
pub enum PairingError {
    #[error("O código não confere.")]
    Unknown,
    #[error("O código expirou. Rode regents-device pair de novo.")]
    Expired,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for PairingError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn start_pairing(input: &StartPairing) -> laravel::Result<PairingStarted> {
    let platform = DevicePlatform::try_from(input.platform).map_err(|_| laravel::abort(422))?;
    let hostname: String = input.hostname.chars().take(NAME_LIMIT).collect();
    let device_code = laravel::str::random(43);

    for attempt in 1..=USER_CODE_ATTEMPTS {
        let user_code = user_code();
        let created = db::transaction(async |_| {
            create!(PairingRequest {
                device_code_hash: token_hash(&device_code),
                user_code: user_code.as_str(),
                hostname: hostname.as_str(),
                platform,
                daemon_version: input.daemon_version.as_str(),
            })
            .await
        })
        .await;

        match created {
            Err(error) if db::is_unique_violation(&error) && attempt < USER_CODE_ATTEMPTS => continue,
            created => {
                created?;

                return Ok(PairingStarted {
                    device_code,
                    approval_url: format!(
                        "{}/devices/pair?code={}",
                        laravel::config().app.url.trim_end_matches('/'),
                        format_user_code(&user_code)
                    ),
                    user_code: format_user_code(&user_code),
                    interval: 5,
                    expires_in: PairingRequest::LIFETIME_MINUTES as u64 * 60,
                });
            }
        }
    }

    unreachable!("the last attempt returns")
}

/// The `Pending` request of the code, for the page where the `User` compares it with the terminal.
pub async fn pending_pairing(user_code: &str) -> Result<PairingRequest, PairingError> {
    let request = PairingRequest::query()
        .filter(PairingRequest::user_code.eq(valid_code(user_code)?))
        .first()
        .await?;

    pending(request)
}

pub async fn approve_pairing(user: &User, user_code: &str) -> Result<Device, PairingError> {
    let code = valid_code(user_code)?;

    db::transaction(async |_| {
        let request = PairingRequest::query()
            .filter(PairingRequest::user_code.eq(&code))
            .lock_for_update()
            .first()
            .await?;
        let mut request = match pending(request) {
            Ok(request) => request,
            Err(refusal) => return Ok(Err(refusal)),
        };

        let device = create!(Device {
            user_id: user.id,
            name: request.hostname.as_str(),
            platform: request.platform,
            daemon_version: request.daemon_version.as_str(),
        })
        .await?;
        audit_events::record(
            user,
            Subject::new(None, AuditSubject::Device, device.id, &device.name),
            AuditAction::Paired,
            None,
            Some(device_fields(&device)),
        )
        .await?;
        update!(request {
            approved_at: laravel::now(),
            approved_by_user_id: user.id,
            device_id: device.id,
        })
        .await?;

        Ok(Ok(device))
    })
    .await?
}

fn valid_code(user_code: &str) -> Result<String, PairingError> {
    normalize_user_code(user_code).ok_or(PairingError::Unknown)
}

fn pending(request: Option<PairingRequest>) -> Result<PairingRequest, PairingError> {
    let request = request.ok_or(PairingError::Unknown)?;

    match request.state(laravel::now()) {
        PairingState::Pending => Ok(request),
        _ => Err(PairingError::Expired),
    }
}

/// `None` when no request has this code. An approved request hands the token over once: the same transaction
/// consumes it.
pub async fn poll_pairing(device_code: &str) -> laravel::Result<Option<TokenStatus>> {
    db::transaction(async |_| {
        let Some(mut request) = PairingRequest::query()
            .filter(PairingRequest::device_code_hash.eq(token_hash(device_code)))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(None);
        };

        let status = match request.state(laravel::now()) {
            PairingState::Pending => TokenStatus::Pending,
            PairingState::Consumed | PairingState::Expired => TokenStatus::Expired,
            PairingState::Approved => {
                let mut device = Device::find_or_fail(request.device_id.or_abort(500)?).await?;
                if device.state == DeviceState::Revoked {
                    return Ok(Some(TokenStatus::Expired));
                }
                let approver = User::find_or_fail(request.approved_by_user_id.or_abort(500)?).await?;
                let token = laravel::str::random(43);
                update!(device {
                    token_hash: token_hash(&token)
                })
                .await?;
                update!(request {
                    consumed_at: laravel::now()
                })
                .await?;

                TokenStatus::Approved {
                    token,
                    approved_by: approver.name,
                    device: regents_protocol::channel::DeviceRef {
                        id: device.id,
                        name: device.name,
                    },
                }
            }
        };

        Ok(Some(status))
    })
    .await
}

/// The owner of the `Device` revokes it, from the page or from the daemon.
pub async fn revoke_device(device: &Device) -> laravel::Result<()> {
    let owner = User::find_or_fail(device.user_id).await?;

    revoke_device_as(Actor::User(&owner), device).await
}

/// The connections of the daemons live in the server: when the host CLI revokes, `close_revoked` ends them there.
pub async fn revoke_device_as(actor: Actor<'_>, device: &Device) -> laravel::Result<()> {
    db::transaction(async |tx| {
        let mut device = Device::query()
            .filter(Device::id.eq(device.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if device.state == DeviceState::Revoked {
            return Ok(());
        }
        let grants = active_grants(device.id).await?;
        let grant_workspace_ids = workspace_ids(&grants);
        revoke_grants(tx, actor, &grants).await?;
        let before = device_fields(&device);
        update!(device {
            state: DeviceState::Revoked,
            revoked_at: laravel::now(),
            token_hash: None::<String>,
        })
        .await?;
        record_device(
            actor,
            &device,
            &grant_workspace_ids,
            AuditAction::Revoked,
            before,
            device_fields(&device),
        )
        .await?;
        let updated = DeviceUpdated {
            device_id: device.id,
            state: DeviceState::Revoked,
            outdated: device.outdated,
            recipients: device_recipients(&device, &grant_workspace_ids).await?,
        };

        tx.after_commit(|| async move { updated.dispatch().await }).await
    })
    .await?;

    let hub = laravel::resolve::<DeviceHub>().await?;
    hub.send(device.id, ServerMessage::Revoked);
    hub.close(device.id);

    Ok(())
}

/// Ends the connection of every `Device` that another process revoked: the host CLI has no hub of its own.
pub async fn close_revoked(hub: Inject<DeviceHub>) -> laravel::Result<()> {
    let revoked = Device::query()
        .filter(Device::id.is_in(hub.connected_device_ids()) & Device::state.eq(DeviceState::Revoked))
        .get()
        .await?;
    for device in revoked {
        hub.send(device.id, ServerMessage::Revoked);
        hub.close(device.id);
    }

    Ok(())
}

/// The owner renames the `Device`. Its name in each `Workspace` where it has a grant is the same name.
pub async fn rename_device(actor: &User, device: &Device, name: String) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut current = Device::query()
            .filter(Device::id.eq(device.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let before = device_fields(&current);
        update!(current { name: name }).await?;
        let workspaces = active_workspace_ids(current.id).await?;
        record_device(
            actor,
            &current,
            &workspaces,
            AuditAction::Updated,
            before,
            device_fields(&current),
        )
        .await
    })
    .await
}

/// The fields of a `Device` that an `AuditEvent` records.
fn device_fields(device: &Device) -> Value {
    json!({ "name": device.name, "state": device.state })
}

/// One event for each `Workspace` where the `Device` has a grant. A `Device` with none gets one without a `Workspace`,
/// which only its owner sees.
async fn record_device(
    actor: impl Into<Actor<'_>>,
    device: &Device,
    workspace_ids: &[i64],
    action: AuditAction,
    before: Value,
    after: Value,
) -> laravel::Result<()> {
    let actor = actor.into();
    if workspace_ids.is_empty() {
        let subject = Subject::new(None, AuditSubject::Device, device.id, &device.name);
        return audit_events::changed(actor, subject, action, before, after).await;
    }
    for workspace_id in workspace_ids {
        let subject = Subject::new(Some(*workspace_id), AuditSubject::Device, device.id, &device.name);
        audit_events::changed(actor, subject, action, before.clone(), after.clone()).await?;
    }

    Ok(())
}

/// The (`Workspace`, `User`s) pairs that see the `Device`: its owner, in each `Workspace` where they are an active
/// `Member`, and every active `Member` of the `Workspace`s in `grant_workspace_ids`.
pub async fn device_recipients(device: &Device, grant_workspace_ids: &[i64]) -> laravel::Result<Vec<(i64, Vec<i64>)>> {
    let members = Member::query()
        .filter(
            Member::removed_at.is_null()
                & (Member::user_id.eq(device.user_id) | Member::workspace_id.is_in(grant_workspace_ids)),
        )
        .order_by(Member::workspace_id)
        .order_by(Member::user_id)
        .get()
        .await?;
    let mut recipients: Vec<(i64, Vec<i64>)> = Vec::new();
    for member in members {
        match recipients.last_mut() {
            Some((workspace_id, user_ids)) if *workspace_id == member.workspace_id => user_ids.push(member.user_id),
            _ => recipients.push((member.workspace_id, vec![member.user_id])),
        }
    }

    Ok(recipients)
}
