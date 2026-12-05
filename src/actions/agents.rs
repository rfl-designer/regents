use laravel::db::{self, AnyTransaction};
use laravel::model::{create, update};

use crate::actions::device_grants::{lock_device, lock_workspace};
use crate::events::AgentUpdated;
use crate::models::{
    Agent, AgentActivity, AgentChannelParticipant, AgentCli, Channel, DeviceGrant, DeviceState, Kit, Member,
    is_valid_model, is_valid_name, normalize_name,
};
use crate::support::paths::{contains, normalize_absolute};

pub struct NewAgent {
    pub name: String,
    pub device_grant_id: i64,
    pub root: String,
    pub model: Option<String>,
    pub kit: Kit,
    pub invite_default: bool,
}

#[derive(Debug, thiserror::Error)]
pub enum AgentError {
    #[error("Use letras, números e hífens.")]
    InvalidName,
    #[error("Já existe um Agent com este nome.")]
    NameTaken,
    #[error("Já existe um Agent com este visual.")]
    KitTaken,
    #[error("Este DeviceGrant não está disponível.")]
    GrantUnavailable,
    #[error("O Device está offline. Inicie o daemon na máquina com regents-device run.")]
    DeviceOffline,
    #[error("O claude não está instalado no Device.")]
    CliMissing,
    #[error("Rode claude e faça login na máquina.")]
    CliLoggedOut,
    #[error("A raiz precisa ficar dentro de uma pasta do DeviceGrant.")]
    RootOutside,
    #[error("Use letras, números, ponto, hífen, sublinhado e dois-pontos.")]
    InvalidModel,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for AgentError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// Locks the `Workspace`, the default `Channel` (shared) and then the `Device`: the inserts take key shares on them,
/// and `remove_member` and `revoke_device` hold them in this order. The `Workspace` lock also makes the name and kit
/// checks safe against a concurrent creation.
pub async fn create_agent(member: &Member, input: NewAgent) -> Result<Agent, AgentError> {
    let name = normalize_name(&input.name);
    if !is_valid_name(&name) {
        return Err(AgentError::InvalidName);
    }
    if input.model.as_deref().is_some_and(|model| !is_valid_model(model)) {
        return Err(AgentError::InvalidModel);
    }
    let Some(device_id) = grant_device_id(member.workspace_id, input.device_grant_id).await? else {
        return Err(AgentError::GrantUnavailable);
    };

    db::transaction(async |_| {
        let workspace = lock_workspace(member.workspace_id).await?;
        let default_channel = match input.invite_default.then_some(workspace.default_channel_id).flatten() {
            Some(id) => {
                Channel::query()
                    .filter(Channel::id.eq(id))
                    .shared_lock()
                    .first()
                    .await?
            }
            None => None,
        };
        let device = lock_device(device_id).await?;
        let active = Member::query()
            .filter(Member::id.eq(member.id) & Member::removed_at.is_null())
            .exists()
            .await?;
        let grant = DeviceGrant::find_or_fail(input.device_grant_id).await?;
        if !active || grant.revoked_at.is_some() {
            return Ok(Err(AgentError::GrantUnavailable));
        }
        if device.state != DeviceState::Online {
            return Ok(Err(AgentError::DeviceOffline));
        }
        let claude = device.inventory.as_ref().map(|inventory| &inventory.0.claude);
        if !claude.is_some_and(|claude| claude.installed) {
            return Ok(Err(AgentError::CliMissing));
        }
        if !claude.is_some_and(|claude| claude.logged_in) {
            return Ok(Err(AgentError::CliLoggedOut));
        }
        let root = match normalize_absolute(&input.root) {
            Some(root) if grant.folders.0.iter().any(|folder| contains(folder, &root)) => root,
            _ => return Ok(Err(AgentError::RootOutside)),
        };
        let taken = Agent::query()
            .filter(Agent::workspace_id.eq(member.workspace_id))
            .get()
            .await?;
        if taken.iter().any(|agent| agent.name == name) {
            return Ok(Err(AgentError::NameTaken));
        }
        if taken.iter().any(|agent| agent.kit() == input.kit) {
            return Ok(Err(AgentError::KitTaken));
        }

        let agent = create!(Agent {
            workspace_id: member.workspace_id,
            device_grant_id: grant.id,
            name: name.as_str(),
            cli: AgentCli::Claude,
            model: input.model.clone(),
            root,
            kit_shape: input.kit.shape,
            kit_color: input.kit.color,
            kit_eyes: input.kit.eyes,
        })
        .await?;
        if let Some(channel) = default_channel {
            create!(AgentChannelParticipant {
                channel_id: channel.id,
                agent_id: agent.id,
            })
            .await?;
        }

        Ok(Ok(agent))
    })
    .await?
}

/// The `Device` of an active grant of the `Workspace`, read before the locks to know which `Device` to lock.
async fn grant_device_id(workspace_id: i64, grant_id: i64) -> laravel::Result<Option<i64>> {
    Ok(DeviceGrant::query()
        .filter(
            DeviceGrant::id.eq(grant_id)
                & DeviceGrant::workspace_id.eq(workspace_id)
                & DeviceGrant::revoked_at.is_null(),
        )
        .first()
        .await?
        .map(|grant| grant.device_id))
}

/// The caller holds the lock of the `Device` of each grant. An `Agent` that is already paused keeps its `paused_at`.
/// Returns the ids of the `Agent`s this call paused.
pub(crate) async fn pause_agents(tx: &mut AnyTransaction<'_>, grant_ids: &[i64]) -> laravel::Result<Vec<i64>> {
    let agents = Agent::query()
        .filter(Agent::device_grant_id.is_in(grant_ids) & Agent::paused_at.is_null())
        .order_by(Agent::id)
        .lock_for_update()
        .get()
        .await?;
    let ids: Vec<i64> = agents.iter().map(|agent| agent.id).collect();
    update!(Agent::query().filter(Agent::id.is_in(&ids)) {
        paused_at: laravel::now(),
    })
    .await?;

    for agent in agents {
        let updated = AgentUpdated {
            workspace_id: agent.workspace_id,
            agent_id: agent.id,
            paused: true,
            activity: AgentActivity::Idle,
            recipient_user_ids: active_user_ids(agent.workspace_id).await?,
        };
        tx.after_commit(|| async move { updated.dispatch().await }).await?;
    }

    Ok(ids)
}

pub(crate) async fn active_user_ids(workspace_id: i64) -> laravel::Result<Vec<i64>> {
    Ok(Member::query()
        .filter(Member::workspace_id.eq(workspace_id) & Member::removed_at.is_null())
        .order_by(Member::user_id)
        .get()
        .await?
        .into_iter()
        .map(|member| member.user_id)
        .collect())
}
