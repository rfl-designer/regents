use laravel::db::{self, AnyTransaction};
use laravel::model::{create, update};
use serde_json::{Value, json};

use crate::actions::agent_instructions::{self, INSTRUCTIONS_LIMIT};
use crate::actions::audit_events::{self, Actor, Subject};
use crate::actions::device_grants::{lock_device, lock_workspace};
use crate::actions::maestro;
use crate::actions::runs::{activity, dispatch};
use crate::events::AgentUpdated;
use crate::models::{
    Agent, AgentActivity, AgentChannelParticipant, AgentCli, AgentSecret, AgentShape, AuditAction, AuditSubject,
    AutonomyLevel, Channel, Device, DeviceGrant, DeviceState, Kit, Member, User, is_valid_model, is_valid_name,
    normalize_name,
};
use crate::support::paths::{contains, normalize_absolute};

pub struct NewAgent {
    pub name: String,
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub device_grant_id: i64,
    pub root: String,
    pub cli: AgentCli,
    pub model: Option<String>,
    pub kit: Kit,
    pub invite_default: bool,
    /// Without a level, the `Agent` starts at `EditsAllowed`, lowered to the cap of the `DeviceGrant`.
    pub autonomy: Option<AutonomyLevel>,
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
    #[error("O Device está offline. Inicie o daemon na máquina com regents-device service.")]
    DeviceOffline,
    #[error("O {} não está instalado no Device.", .0.as_str())]
    CliMissing(AgentCli),
    #[error("{}", .0.login_hint())]
    CliLoggedOut(AgentCli),
    #[error("A raiz precisa ficar dentro de uma pasta do DeviceGrant.")]
    RootOutside,
    #[error("Use letras, números, ponto, hífen, sublinhado e dois-pontos.")]
    InvalidModel,
    #[error("A descrição tem {} caracteres e o limite é 256.", .0)]
    DescriptionTooLong(usize),
    #[error("As instruções têm {} bytes e o limite é {}. Nada foi gravado.", .0, INSTRUCTIONS_LIMIT)]
    InstructionsTooLong(usize),
    #[error("O teto do DeviceGrant é {}.", .0.label())]
    AboveCap(AutonomyLevel),
    /// The `Maestro` is fixed: nobody archives it or takes it out of a `Channel`.
    #[error("{0}")]
    MaestroFixed(&'static str),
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
pub async fn create_agent(actor: impl Into<Actor<'_>>, member: &Member, input: NewAgent) -> Result<Agent, AgentError> {
    let actor = actor.into();
    let name = checked_name_and_model(&input.name, input.model.as_deref())?;
    let description = checked_description(input.description.as_deref())?;
    let instructions = agent_instructions::checked(input.instructions.as_deref().unwrap_or_default())
        .map_err(AgentError::InstructionsTooLong)?;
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
        if let Err(refusal) = ready(&device, input.cli) {
            return Ok(Err(refusal));
        }
        let root = match normalize_absolute(&input.root) {
            Some(root) if grant.folders.0.iter().any(|folder| contains(folder, &root)) => root,
            _ => return Ok(Err(AgentError::RootOutside)),
        };
        let taken = Agent::query()
            .filter(Agent::workspace_id.eq(member.workspace_id))
            .get()
            .await?;
        if maestro::is_reserved(&name) || taken.iter().any(|agent| agent.name == name) {
            return Ok(Err(AgentError::NameTaken));
        }
        if input.kit.shape == AgentShape::Maestro || taken.iter().any(|agent| agent.kit() == input.kit) {
            return Ok(Err(AgentError::KitTaken));
        }

        let autonomy = match input.autonomy {
            Some(level) if level > grant.autonomy_cap => return Ok(Err(AgentError::AboveCap(grant.autonomy_cap))),
            Some(level) => level,
            None => AutonomyLevel::EditsAllowed.effective(grant.autonomy_cap),
        };

        let agent = create!(Agent {
            workspace_id: member.workspace_id,
            device_grant_id: grant.id,
            name: name.as_str(),
            description: description.clone(),
            instructions: instructions.clone(),
            instructions_revision: i32::from(instructions.is_some()),
            cli: input.cli,
            model: input.model.clone(),
            root,
            autonomy: autonomy,
            kit_shape: input.kit.shape,
            kit_color: input.kit.color,
            kit_eyes: input.kit.eyes,
        })
        .await?;
        audit_events::created(
            actor,
            Subject::new(Some(agent.workspace_id), AuditSubject::Agent, agent.id, &agent.name),
            audited_fields(&agent),
        )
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

/// The CLI is installed and logged in on the last inventory of the `Device`.
fn ready(device: &Device, cli: AgentCli) -> Result<(), AgentError> {
    let inventory = device
        .inventory
        .as_ref()
        .and_then(|inventory| inventory.0.cli(cli.as_str()));
    if !inventory.is_some_and(|inventory| inventory.installed) {
        return Err(AgentError::CliMissing(cli));
    }
    if !inventory.is_some_and(|inventory| inventory.logged_in) {
        return Err(AgentError::CliLoggedOut(cli));
    }
    Ok(())
}

fn checked_name_and_model(raw_name: &str, model: Option<&str>) -> Result<String, AgentError> {
    let name = normalize_name(raw_name);
    if !is_valid_name(&name) {
        return Err(AgentError::InvalidName);
    }
    if model.is_some_and(|model| !is_valid_model(model)) {
        return Err(AgentError::InvalidModel);
    }

    Ok(name)
}

/// One line: each run of spaces and line breaks becomes one space. An empty text is no description.
fn checked_description(raw: Option<&str>) -> Result<Option<String>, AgentError> {
    let text = raw.unwrap_or_default().replace('\0', "");
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    let length = line.chars().count();
    if length > 256 {
        return Err(AgentError::DescriptionTooLong(length));
    }

    Ok((!line.is_empty()).then_some(line))
}

pub struct AgentChanges {
    pub name: String,
    pub description: Option<String>,
    pub model: Option<String>,
    pub kit: Kit,
    pub root: String,
    pub autonomy: AutonomyLevel,
    /// `None` keeps the CLI.
    pub cli: Option<AgentCli>,
}

/// Edits the fields of the `Agent`. It does not look at the `Device`, the inventory or the pause: editing never
/// reactivates a paused `Agent`. A new root or a new CLI moves every `AgentSession` to a new version and clears its
/// native session, because the session belongs to the old folder or to the old CLI. A new CLI must be ready in the last
/// inventory of the `Device`. A `Session` that had one is marked to start the next `Run` with the
/// transcript. Then it tells the `Device` to start what the change frees. The `Workspace` lock makes
/// the name and kit checks safe against a concurrent creation, and comes before the `Device` lock, which comes before the
/// `Agent` lock. The cap is read after the `Device` lock, so a concurrent `update_grant` never crosses the new level.
/// An `Agent` keeps a level above a lowered cap until someone raises it.
/// For the `Maestro`, the name, the description and the kit stay as they are, whatever the changes say.
pub async fn update_agent(actor: &User, agent: &Agent, input: AgentChanges) -> Result<Agent, AgentError> {
    let input = if agent.is_maestro {
        AgentChanges {
            name: agent.name.clone(),
            description: agent.description.clone(),
            kit: agent.kit(),
            ..input
        }
    } else {
        input
    };
    let name = checked_name_and_model(&input.name, input.model.as_deref())?;
    let description = checked_description(input.description.as_deref())?;
    let Some(grant_id) = agent.device_grant_id else {
        return Err(AgentError::GrantUnavailable);
    };

    let outcome = db::transaction(async |_| {
        lock_workspace(agent.workspace_id).await?;
        let device_id = DeviceGrant::find_or_fail(grant_id).await?.device_id;
        let device = lock_device(device_id).await?;
        let mut current = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let Some(current_grant_id) = current.device_grant_id else {
            return Ok(Err(AgentError::GrantUnavailable));
        };
        let grant = DeviceGrant::find_or_fail(current_grant_id).await?;
        let root = match normalize_absolute(&input.root) {
            Some(root) if grant.folders.0.iter().any(|folder| contains(folder, &root)) => root,
            _ => return Ok(Err(AgentError::RootOutside)),
        };
        if input.autonomy != current.autonomy && input.autonomy > grant.autonomy_cap {
            return Ok(Err(AgentError::AboveCap(grant.autonomy_cap)));
        }
        let others = Agent::query()
            .filter(Agent::workspace_id.eq(current.workspace_id) & Agent::id.ne(current.id))
            .get()
            .await?;
        let reserved = !current.is_maestro;
        if (reserved && maestro::is_reserved(&name)) || others.iter().any(|other| other.name == name) {
            return Ok(Err(AgentError::NameTaken));
        }
        if (reserved && input.kit.shape == AgentShape::Maestro) || others.iter().any(|other| other.kit() == input.kit) {
            return Ok(Err(AgentError::KitTaken));
        }

        let cli = input.cli.unwrap_or(current.cli);
        if cli != current.cli
            && let Err(refusal) = ready(&device, cli)
        {
            return Ok(Err(refusal));
        }
        let root_changed = root != current.root || cli != current.cli;
        // The model of the old CLI is never valid on the new one: a `haiku` on codex fails every Run.
        let model = if cli != current.cli && input.model == current.model {
            None
        } else {
            input.model.clone()
        };
        let before = audited_fields(&current);
        update!(current {
            cli: cli,
            name: name.as_str(),
            description: description.clone(),
            model: model,
            kit_shape: input.kit.shape,
            kit_color: input.kit.color,
            kit_eyes: input.kit.eyes,
            root: root,
            autonomy: input.autonomy,
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::Agent,
                current.id,
                &current.name,
            ),
            AuditAction::Updated,
            before,
            audited_fields(&current),
        )
        .await?;
        if root_changed {
            let (agent_id, now) = (current.id, laravel::now());
            db::query!(
                "UPDATE agent_sessions
                 SET version = version + 1,
                     reseed = reseed OR native_session_id IS NOT NULL,
                     native_session_id = NULL,
                     updated_at = {now}
                 WHERE agent_id = {agent_id}"
            )
            .update()
            .await?;
        }

        Ok(Ok((current, root_changed)))
    })
    .await??;

    let (updated, root_changed) = outcome;
    AgentUpdated {
        workspace_id: updated.workspace_id,
        agent_id: updated.id,
        name: updated.name.clone(),
        kit: updated.kit(),
        paused: updated.is_paused(),
        activity: activity(updated.id).await?,
        recipient_user_ids: active_user_ids(updated.workspace_id).await?,
    }
    .dispatch()
    .await?;
    if root_changed && let Some(grant_id) = updated.device_grant_id {
        let grant = DeviceGrant::find_or_fail(grant_id).await?;
        dispatch(grant.device_id).await?;
    }

    Ok(updated)
}

/// Where the `Maestro` runs: the `DeviceGrant`, the root inside one of its folders, the CLI and the model.
pub struct MaestroBinding {
    pub device_grant_id: i64,
    pub root: String,
    pub cli: AgentCli,
    pub model: Option<String>,
}

/// Binds the `Maestro` to a `DeviceGrant`, with the checks of `create_agent` in the same order. Its `AutonomyLevel` goes
/// down to the limit of the new `DeviceGrant` when it is above: the second value is the new level, only then. Every
/// `Session` moves to a new version, as for a new root; a `Run` in progress ends where it started.
pub async fn bind_maestro(
    actor: &User,
    agent: &Agent,
    binding: MaestroBinding,
) -> Result<(Agent, Option<AutonomyLevel>), AgentError> {
    if !agent.is_maestro {
        return Err(AgentError::GrantUnavailable);
    }
    if !binding.model.as_deref().is_none_or(is_valid_model) {
        return Err(AgentError::InvalidModel);
    }
    let Some(device_id) = grant_device_id(agent.workspace_id, binding.device_grant_id).await? else {
        return Err(AgentError::GrantUnavailable);
    };

    let (bound, lowered) = db::transaction(async |_| {
        lock_workspace(agent.workspace_id).await?;
        let device = lock_device(device_id).await?;
        let grant = DeviceGrant::find_or_fail(binding.device_grant_id).await?;
        if grant.revoked_at.is_some() {
            return Ok(Err(AgentError::GrantUnavailable));
        }
        if device.state != DeviceState::Online {
            return Ok(Err(AgentError::DeviceOffline));
        }
        if let Err(refusal) = ready(&device, binding.cli) {
            return Ok(Err(refusal));
        }
        let root = match normalize_absolute(&binding.root) {
            Some(root) if grant.folders.0.iter().any(|folder| contains(folder, &root)) => root,
            _ => return Ok(Err(AgentError::RootOutside)),
        };
        let mut current = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let lowered = (current.autonomy > grant.autonomy_cap).then_some(grant.autonomy_cap);
        let before = audited_fields(&current);
        update!(current {
            device_grant_id: Some(grant.id),
            root: root,
            cli: binding.cli,
            model: binding.model.clone(),
            autonomy: lowered.unwrap_or(current.autonomy),
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::Agent,
                current.id,
                &current.name,
            ),
            AuditAction::Updated,
            before,
            audited_fields(&current),
        )
        .await?;
        new_session_versions(&[current.id]).await?;

        Ok(Ok((current, lowered)))
    })
    .await??;

    AgentUpdated {
        workspace_id: bound.workspace_id,
        agent_id: bound.id,
        name: bound.name.clone(),
        kit: bound.kit(),
        paused: bound.is_paused(),
        activity: activity(bound.id).await?,
        recipient_user_ids: active_user_ids(bound.workspace_id).await?,
    }
    .dispatch()
    .await?;
    dispatch(device_id).await?;

    Ok((bound, lowered))
}

/// Every `Session` of these `Agent`s moves to a new version: the next `Run` starts a new native session, with the
/// transcript when the old one had a native session.
async fn new_session_versions(agent_ids: &[i64]) -> laravel::Result<()> {
    if agent_ids.is_empty() {
        return Ok(());
    }
    let now = laravel::now();
    db::query!(
        "UPDATE agent_sessions
         SET version = version + 1,
             reseed = reseed OR native_session_id IS NOT NULL,
             native_session_id = NULL,
             updated_at = {now}
         WHERE agent_id IN ({...agent_ids})"
    )
    .update()
    .await?;

    Ok(())
}

/// The `Maestro`s bound to these grants become unbound, and their `Session`s move to a new version. The caller holds the
/// lock of the `Device` of each grant. Returns their ids: the caller stops their `Run`s.
pub(crate) async fn unbind_maestros(
    tx: &mut AnyTransaction<'_>,
    actor: Actor<'_>,
    grant_ids: &[i64],
) -> laravel::Result<Vec<i64>> {
    let maestros = Agent::query()
        .filter(Agent::device_grant_id.is_in(grant_ids) & Agent::is_maestro.eq(true))
        .order_by(Agent::id)
        .lock_for_update()
        .get()
        .await?;
    let ids: Vec<i64> = maestros.iter().map(|agent| agent.id).collect();
    if ids.is_empty() {
        return Ok(ids);
    }
    update!(Agent::query().filter(Agent::id.is_in(&ids)) {
        device_grant_id: None::<i64>,
        root: "",
    })
    .await?;
    new_session_versions(&ids).await?;

    for agent in maestros {
        let mut unbound = agent.clone();
        unbound.device_grant_id = None;
        unbound.root = String::new();
        audit_events::changed(
            actor,
            Subject::new(Some(agent.workspace_id), AuditSubject::Agent, agent.id, &agent.name),
            AuditAction::Updated,
            audited_fields(&agent),
            audited_fields(&unbound),
        )
        .await?;
        let updated = AgentUpdated {
            workspace_id: agent.workspace_id,
            agent_id: agent.id,
            name: agent.name.clone(),
            kit: agent.kit(),
            paused: false,
            activity: AgentActivity::Idle,
            recipient_user_ids: active_user_ids(agent.workspace_id).await?,
        };
        tx.after_commit(|| async move { updated.dispatch().await }).await?;
    }

    Ok(ids)
}

/// Writes the secret, or replaces the value of one with the same name. The value never reaches an `AuditEvent`, and a
/// save with the same value writes nothing.
pub async fn store_secret(actor: &User, agent: &Agent, name: &str, value: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        let known = AgentSecret::query()
            .filter(AgentSecret::agent_id.eq(agent.id) & AgentSecret::name.eq(name))
            .first()
            .await?;
        match known {
            Some(secret) if secret.value.as_str() == value => {}
            Some(mut secret) => {
                update!(secret { value: value }).await?;
                audit_events::noted(
                    actor,
                    Subject::new(
                        Some(agent.workspace_id),
                        AuditSubject::AgentSecret,
                        secret.id,
                        &secret.name,
                    ),
                    AuditAction::ValueChanged,
                )
                .await?;
            }
            None => {
                let secret = create!(AgentSecret {
                    agent_id: agent.id,
                    name: name,
                    value: value,
                })
                .await?;
                audit_events::created(
                    actor,
                    Subject::new(
                        Some(agent.workspace_id),
                        AuditSubject::AgentSecret,
                        secret.id,
                        &secret.name,
                    ),
                    json!({ "name": secret.name }),
                )
                .await?;
            }
        }

        Ok(())
    })
    .await
}

/// Archives the `Agent`: its row stays, and it leaves the lists, the invitations and the triggers. An `Agent` that is
/// already archived keeps its date and writes no `AuditEvent`.
/// The `Maestro` is never archived: it is the same `Agent` for the whole life of the `Workspace`.
pub async fn archive_agent(actor: &User, agent: &Agent) -> Result<(), AgentError> {
    if agent.is_maestro {
        return Err(AgentError::MaestroFixed(maestro::NOT_ARCHIVED));
    }
    db::transaction(async |_| {
        let mut current = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if current.is_archived() {
            return Ok(());
        }
        update!(current {
            archived_at: laravel::now(),
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::Agent,
                current.id,
                &current.name,
            ),
            AuditAction::Archived,
            json!({ "archived": false }),
            json!({ "archived": true }),
        )
        .await
    })
    .await?;

    Ok(())
}

/// Deletes the secret of the `Agent` with this id. A secret of another `Agent` is not there.
pub async fn remove_secret(actor: &User, agent: &Agent, secret_id: i64) -> laravel::Result<()> {
    db::transaction(async |_| {
        let Some(secret) = AgentSecret::query()
            .filter(AgentSecret::id.eq(secret_id) & AgentSecret::agent_id.eq(agent.id))
            .first()
            .await?
        else {
            return Ok(());
        };
        AgentSecret::query()
            .filter(AgentSecret::id.eq(secret.id))
            .delete()
            .await?;
        audit_events::removed(
            actor,
            Subject::new(
                Some(agent.workspace_id),
                AuditSubject::AgentSecret,
                secret.id,
                &secret.name,
            ),
            json!({ "name": secret.name }),
        )
        .await?;

        Ok(())
    })
    .await
}

/// The fields of an `Agent` that an `AuditEvent` records. Its name, root and model are copies, so the row reads the same
/// after the `Agent` changes again.
pub(crate) fn audited_fields(agent: &Agent) -> Value {
    let mut fields = json!({
        "name": agent.name,
        "description": agent.description,
        "instructions": agent.instructions,
        "cli": agent.cli,
        "model": agent.model,
        "root": agent.root,
        "autonomy": agent.autonomy,
        "kit": agent.kit(),
    });
    // The `Maestro` has no kit to show: its reserved one is only how the row is stored.
    if agent.is_maestro
        && let Some(fields) = fields.as_object_mut()
    {
        fields.remove("kit");
    }

    fields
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
    // The `Maestro` is never paused: a revocation unbinds it (`unbind_maestros`).
    let agents = Agent::query()
        .filter(Agent::device_grant_id.is_in(grant_ids) & Agent::paused_at.is_null() & Agent::is_maestro.eq(false))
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
            name: agent.name.clone(),
            kit: agent.kit(),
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
