use std::collections::{BTreeMap, HashSet};

use laravel::db;
use laravel::model::{create, update};
use serde_json::{Value, json};

use crate::actions::audit_events::{self, Subject};
use crate::actions::device_grants::lock_device;
use crate::actions::runs;
use crate::models::{
    Agent, AgentChannelParticipant, AuditAction, AuditSubject, Channel, ChannelRoot, Device, DeviceGrant, User,
};
use crate::support::paths::{contains, normalize_absolute};

#[derive(Debug, thiserror::Error)]
pub enum ChannelRootError {
    #[error("A pasta precisa ficar dentro de uma pasta do DeviceGrant.")]
    FolderOutside,
}

/// Sets the folder where the `Runs` of `channel` start on `device`, or clears it with `None`. The folder must be inside a
/// folder of a `DeviceGrant` of the `Device` in the `Workspace` that is not revoked, read under the `Device` lock so that a
/// revoke cannot pass between the check and the write. The lock also serializes two writes of the same pair, also the
/// first one, when there is no row yet. A change restarts the native sessions it affects.
pub async fn set(
    actor: &User,
    channel: &Channel,
    device: &Device,
    folder: Option<String>,
) -> laravel::Result<Result<Option<ChannelRoot>, ChannelRootError>> {
    let outcome = db::transaction(async |_| {
        lock_device(device.id).await?;
        let grants = DeviceGrant::query()
            .filter(
                DeviceGrant::device_id.eq(device.id)
                    & DeviceGrant::workspace_id.eq(channel.workspace_id)
                    & DeviceGrant::revoked_at.is_null(),
            )
            .get()
            .await?;
        let current = ChannelRoot::query()
            .filter(ChannelRoot::channel_id.eq(channel.id) & ChannelRoot::device_id.eq(device.id))
            .first()
            .await?;
        let folder = match folder.as_deref().map(normalize_absolute) {
            None => None,
            Some(Some(folder))
                if grants
                    .iter()
                    .flat_map(|grant| &grant.folders.0)
                    .any(|root| contains(root, &folder)) =>
            {
                Some(folder)
            }
            Some(_) => return Ok(Err(ChannelRootError::FolderOutside)),
        };
        if current.as_ref().map(|root| &root.folder) == folder.as_ref() {
            return Ok(Ok(current));
        }

        let subject = Subject::new(
            Some(channel.workspace_id),
            AuditSubject::ChannelRoot,
            channel.id,
            &format!("{} · {}", channel.name, device.name),
        );
        let saved = match (current, folder) {
            (None, Some(folder)) => {
                let root = create!(ChannelRoot {
                    channel_id: channel.id,
                    device_id: device.id,
                    folder: folder
                })
                .await?;
                audit_events::created(actor, subject, fields(channel, device, &root.folder)).await?;
                Some(root)
            }
            (Some(mut root), Some(folder)) => {
                let before = fields(channel, device, &root.folder);
                update!(root { folder: folder }).await?;
                let after = fields(channel, device, &root.folder);
                audit_events::record(actor, subject, AuditAction::Updated, Some(before), Some(after)).await?;
                Some(root)
            }
            (Some(root), None) => {
                ChannelRoot::query()
                    .filter(ChannelRoot::id.eq(root.id))
                    .delete()
                    .await?;
                audit_events::removed(actor, subject, fields(channel, device, &root.folder)).await?;
                None
            }
            (None, None) => None,
        };
        restart_sessions(channel.id, device.id).await?;

        Ok(Ok(saved))
    })
    .await?;

    if outcome.is_ok() {
        runs::dispatch(device.id).await?;
    }

    Ok(outcome)
}

fn fields(channel: &Channel, device: &Device, folder: &str) -> Value {
    json!({ "folder": folder, "device": device.name, "channel_id": channel.id })
}

/// The `Sessions` of the `Channel`, of its `Threads` and of the `Threads` of its `Tasks` (all have it as their root)
/// whose `Agent` is on the `Device`.
async fn restart_sessions(channel_id: i64, device_id: i64) -> laravel::Result<()> {
    let now = laravel::now();
    db::query!(
        "UPDATE agent_sessions
         SET version = version + 1,
             reseed = reseed OR native_session_id IS NOT NULL,
             native_session_id = NULL,
             updated_at = {now}
         WHERE (channel_id = {channel_id}
                OR channel_id IN (SELECT id FROM channels WHERE root_channel_id = {channel_id}))
           AND agent_id IN (SELECT agents.id FROM agents
                            JOIN device_grants ON device_grants.id = agents.device_grant_id
                            WHERE device_grants.device_id = {device_id})"
    )
    .update()
    .await?;

    Ok(())
}

/// One row per `Device` with a `DeviceGrant` of the `Workspace` that is not revoked, by `Device` name: the folders of
/// its grants, the `root` of `channel` and the `Agents` of `channel` whose own grant does not hold that `root`.
pub async fn rows(channel: &Channel) -> laravel::Result<Vec<serde_json::Value>> {
    let grants = DeviceGrant::query()
        .with(DeviceGrant::device)
        .filter(DeviceGrant::workspace_id.eq(channel.workspace_id) & DeviceGrant::revoked_at.is_null())
        .get()
        .await?;
    let roots: BTreeMap<i64, String> = ChannelRoot::query()
        .filter(ChannelRoot::channel_id.eq(channel.id))
        .get()
        .await?
        .into_iter()
        .map(|root| (root.device_id, root.folder))
        .collect();
    let participants: Vec<i64> = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel.id))
        .get()
        .await?
        .into_iter()
        .map(|participant| participant.agent_id)
        .collect();
    let mut agents = Agent::query().filter(Agent::id.is_in(&participants)).get().await?;
    agents.sort_by(|a, b| a.name.cmp(&b.name));

    let mut devices: BTreeMap<(String, i64), Vec<&DeviceGrant>> = BTreeMap::new();
    for grant in &grants {
        devices
            .entry((grant.device.name.clone(), grant.device_id))
            .or_default()
            .push(grant);
    }

    Ok(devices
        .into_iter()
        .map(|((device_name, device_id), grants)| {
            let mut seen = HashSet::new();
            let folders: Vec<&String> = grants
                .iter()
                .flat_map(|grant| &grant.folders.0)
                .filter(|folder| seen.insert(*folder))
                .collect();
            let root = roots.get(&device_id);
            let outside = root.is_some_and(|root| !folders.iter().any(|folder| contains(folder, root)));
            let agents_outside: Vec<&str> = root
                .map(|root| {
                    agents
                        .iter()
                        .filter_map(|agent| {
                            let grant = grants.iter().find(|grant| Some(grant.id) == agent.device_grant_id)?;
                            let holds = grant.folders.0.iter().any(|folder| contains(folder, root));
                            (!holds).then_some(agent.name.as_str())
                        })
                        .collect()
                })
                .unwrap_or_default();

            json!({
                "device_id": device_id,
                "device_name": device_name,
                "folders": folders,
                "root": root,
                "outside": outside,
                "agents_outside": agents_outside,
            })
        })
        .collect())
}
