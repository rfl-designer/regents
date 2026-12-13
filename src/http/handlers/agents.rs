use std::collections::HashSet;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::actions::agent_instructions::INSTRUCTIONS_LIMIT;
use crate::actions::agent_memory;
use crate::actions::agents::{AgentChanges, AgentError, NewAgent, create_agent, update_agent};
use crate::actions::approvals::pending_counts;
use crate::actions::budgets;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::http::shell::shell_props;
use crate::models::{
    Agent, AgentChannelParticipant, AgentCli, AgentMcpServer, AgentSecret, AutonomyLevel, Channel, ChannelVisibility,
    ConversationKind, Device, DeviceGrant, Kit, McpServer, Run, RunPayload, RunStatus, Task, Workspace, queue_label,
};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreAgent {
    pub name: String,
    pub description: Option<String>,
    pub instructions: Option<String>,
    pub device_grant_id: i64,
    pub root: String,
    pub cli: Option<AgentCli>,
    pub model: Option<String>,
    pub kit: Kit,
    pub invite_default: bool,
    pub autonomy: Option<AutonomyLevel>,
    /// The guide creates the first `Agent`: its next step is in the general `Channel`.
    pub first_run: Option<bool>,
}

pub async fn create(current: CurrentMember) -> laravel::Result<Response> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    // The reserved kit of the `Maestro` is no kit a `Member` could pick, so it is not among the used ones.
    let used: Vec<Kit> = agents_of(&current.workspace)
        .await?
        .iter()
        .filter(|agent| !agent.is_maestro)
        .map(Agent::kit)
        .collect();
    let form_id = laravel::str::random(16);
    let suggested_kit = Kit::seeded(&form_id, &used.iter().copied().collect::<HashSet<_>>());
    let default_channel = match current.workspace.default_channel_id {
        Some(id) => Channel::find(id).await?,
        None => None,
    };
    let grants = grant_choices(current.workspace.id).await?;

    Ok(Json(json!({
        "form_id": form_id,
        "suggested_kit": suggested_kit,
        "used_kits": used,
        "instructions_limit": INSTRUCTIONS_LIMIT,
        "default_channel": default_channel.map(|channel| json!({ "id": channel.id, "name": channel.name })),
        "grants": grants,
    }))
    .into_response())
}

/// The active `DeviceGrant`s of the `Workspace` an `Agent` can run on, with what the form of an `Agent` shows of each.
async fn grant_choices(workspace_id: i64) -> laravel::Result<Vec<serde_json::Value>> {
    let grants = DeviceGrant::query()
        .with(DeviceGrant::device.with(Device::user))
        .filter(DeviceGrant::workspace_id.eq(workspace_id) & DeviceGrant::revoked_at.is_null())
        .order_by(DeviceGrant::id)
        .get()
        .await?;

    Ok(grants
        .iter()
        .map(|grant| {
            json!({
                "id": grant.id,
                "owner_name": grant.device.user.name,
                "folders": grant.folders.0,
                "autonomy_cap": grant.autonomy_cap,
                "device": { "id": grant.device.id, "name": grant.device.name, "state": grant.device.state },
                "inventory": grant.device.inventory.as_ref().map(|inventory| &inventory.0),
            })
        })
        .collect())
}

pub async fn store(current: CurrentMember, Valid(form): Valid<StoreAgent>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let first_run = form.first_run == Some(true);
    let input = NewAgent {
        name: form.name,
        description: form.description,
        instructions: form.instructions,
        device_grant_id: form.device_grant_id,
        root: form.root,
        cli: form.cli.unwrap_or(AgentCli::Claude),
        model: trimmed(form.model),
        kit: form.kit,
        invite_default: form.invite_default,
        autonomy: form.autonomy,
    };

    match create_agent(&current.user, &current.member, input).await {
        Ok(agent) => Ok(match current.workspace.default_channel_id {
            Some(channel_id) if first_run => channels::redirect(current.workspace.id, channel_id),
            _ => Redirect::to(format!("/workspaces/{}/agents/{}", current.workspace.id, agent.id)),
        }),
        Err(AgentError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with(field_of(&refusal), refusal.to_string()).into()),
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateAgent {
    pub name: String,
    pub description: Option<String>,
    pub root: String,
    pub model: Option<String>,
    pub kit: Kit,
    pub autonomy: AutonomyLevel,
    pub cli: Option<AgentCli>,
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateAgent>,
) -> laravel::Result<Redirect> {
    let agent = current.agent(id).await?;
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let input = AgentChanges {
        name: form.name,
        description: form.description,
        model: trimmed(form.model),
        kit: form.kit,
        root: form.root,
        autonomy: form.autonomy,
        cli: form.cli,
    };

    match update_agent(&current.user, &agent, input).await {
        Ok(agent) => Ok(Redirect::to(format!(
            "/workspaces/{}/agents/{}",
            current.workspace.id, agent.id
        ))),
        Err(AgentError::Database(error)) => Err(error),
        Err(refusal) => Err(InvalidInput::new().with(field_of(&refusal), refusal.to_string()).into()),
    }
}

pub async fn show(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Page> {
    let agent = current.agent(id).await?;
    let (queue, hidden_count) = queue_of(&current, &agent).await?;
    let grant = match agent.device_grant_id {
        Some(grant_id) => Some(
            DeviceGrant::query()
                .with(DeviceGrant::device)
                .filter(DeviceGrant::id.eq(grant_id))
                .first_or_fail()
                .await?,
        ),
        None => None,
    };
    let manages = current.member.can_manage_agents();

    Ok(inertia::render(
        "agents/Show",
        props! {
            shell => shell_props(&current).await?,
            agent => json!({
                "id": agent.id,
                "name": agent.name,
                "description": agent.description,
                "cli": agent.cli,
                "model": agent.model,
                "kit": agent.kit(),
                "paused": agent.is_paused(),
                "paused_reason": agent.is_paused().then_some("DeviceGrant revogado"),
                "archived": agent.is_archived(),
                "is_maestro": agent.is_maestro,
                "root": agent.root,
                "autonomy": agent.autonomy,
                "effective": grant.as_ref().map_or(agent.autonomy, |grant| agent.autonomy.effective(grant.autonomy_cap)),
                "autonomy_cap": grant.as_ref().map(|grant| grant.autonomy_cap),
                "device": grant.as_ref().map(|grant| json!({ "name": grant.device.name, "state": grant.device.state })),
            }),
            budget => budgets::of_agent(&agent, &current.workspace.timezone).await?,
            grant_budget => match (manages, &grant) {
                (true, Some(grant)) => budgets::of_grant(grant, &current.workspace.timezone).await?,
                _ => None,
            },
            edit => grant.as_ref().filter(|_| manages).map(|grant| json!({
                "folders": grant.folders.0,
                "inventory": grant.device.inventory.as_ref().map(|inventory| &inventory.0),
            })),
            tools => match (manages, &grant) {
                (true, Some(grant)) => Some(tools_of(&agent, grant).await?),
                _ => None,
            },
            instructions => json!({
                "content": agent.instructions.as_deref().unwrap_or_default(),
                "revision": agent.instructions_revision,
                "limit": INSTRUCTIONS_LIMIT,
            }),
            memory => match current.member.can_manage_agents() {
                true => Some(serde_json::json!({
                    "content": agent_memory::of(agent.id).await?.map(|memory| memory.content).unwrap_or_default(),
                    "revision": agent_memory::revision(agent.id).await?,
                    "limit": agent_memory::MEMORY_LIMIT,
                    "revisions": agent_memory::revisions(agent.id).await?,
                })),
                false => None,
            },
            channels => visible_channels(&current, &agent).await?,
            // Only an `Owner` or `Admin` binds the `Maestro`.
            binding_grants => match manages && agent.is_maestro {
                true => Some(grant_choices(current.workspace.id).await?),
                false => None,
            },
            queue => queue,
            hidden_count => hidden_count,
        },
    ))
}

/// The `Running` and `Queued` `Run`s of the `Agent` in the `Channel`s where the viewer participates, by trigger time, and
/// how many others there are. Only an `Owner` or `Admin` gets that count.
async fn queue_of(current: &CurrentMember, agent: &Agent) -> laravel::Result<(Vec<serde_json::Value>, Option<usize>)> {
    let runs = Run::query()
        .with(Run::channel)
        .filter(Run::agent_id.eq(agent.id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
        .order_by(Run::triggered_at)
        .order_by(Run::id)
        .get()
        .await?;
    let run_ids: Vec<i64> = runs.iter().map(|run| run.id).collect();
    let pending = pending_counts(&run_ids).await?;
    let mut queue = Vec::new();
    let mut hidden = 0;
    for run in runs {
        if !current.participates(run.channel_id).await? {
            hidden += 1;
            continue;
        }
        let count = pending.get(&run.id).copied().unwrap_or(0);
        let mut payload = serde_json::to_value(RunPayload::new(&run, count))?;
        let root = match run.channel.root_channel_id {
            Some(root_id) => Channel::find_or_fail(root_id).await?,
            None => Channel::clone(&run.channel),
        };
        payload["conversation_label"] = json!(queue_label(&run.channel, &root));
        payload["root_id"] = json!(root.id);
        payload["thread_parent_message_id"] = json!(run.channel.parent_message_id);
        payload["task_id"] = json!(
            Task::query()
                .filter(Task::channel_id.eq(run.channel_id))
                .first()
                .await?
                .map(|task| task.id)
        );
        queue.push(payload);
    }

    Ok((queue, current.member.can_manage_agents().then_some(hidden)))
}

/// The `Channel`s of the `Agent` that the viewer may see: `Public`, or `Private` with the viewer in it.
async fn visible_channels(current: &CurrentMember, agent: &Agent) -> laravel::Result<Vec<serde_json::Value>> {
    let mut channels: Vec<Channel> = AgentChannelParticipant::query()
        .with(AgentChannelParticipant::channel)
        .filter(AgentChannelParticipant::agent_id.eq(agent.id))
        .get()
        .await?
        .into_iter()
        .map(|participant| Channel::clone(&participant.channel))
        .collect();
    channels.sort_by(|a, b| a.name.cmp(&b.name));
    let mut visible = Vec::new();
    for channel in channels {
        if channel.kind != ConversationKind::Channel {
            continue;
        }
        if channel.visibility == ChannelVisibility::Public || current.participates(channel.id).await? {
            visible.push(json!({ "id": channel.id, "name": channel.name, "visibility": channel.visibility }));
        }
    }

    Ok(visible)
}

/// The catalog and the `Device` of the `Agent` with what it enables, and the names of its secrets.
async fn tools_of(agent: &Agent, grant: &DeviceGrant) -> laravel::Result<serde_json::Value> {
    let servers = McpServer::query()
        .filter(McpServer::workspace_id.eq(agent.workspace_id))
        .order_by(McpServer::name)
        .get()
        .await?;
    let chosen = AgentMcpServer::query()
        .filter(AgentMcpServer::agent_id.eq(agent.id))
        .get()
        .await?;
    let secrets = AgentSecret::query()
        .filter(AgentSecret::agent_id.eq(agent.id))
        .order_by(AgentSecret::name)
        .get()
        .await?;
    let declared = grant
        .device
        .inventory
        .as_ref()
        .map(|inventory| inventory.0.mcp_servers.clone())
        .unwrap_or_default();
    let mut local = declared.clone();
    local.extend(
        agent
            .device_mcp
            .0
            .iter()
            .filter(|name| !declared.contains(name))
            .cloned(),
    );

    Ok(json!({
        "servers": servers.iter().map(|server| {
            let choice = chosen.iter().find(|choice| choice.mcp_server_id == server.id);
            json!({
                "id": server.id,
                "name": server.name,
                "down": server.last_error.is_some() || server.checked_at.is_none(),
                "enabled": choice.is_some(),
                "tools": server.offered().map(|tool| json!({
                    "name": tool.name,
                    "risk": tool.base_risk(),
                    "restriction": choice.and_then(|choice| choice.restrictions.0.get(&tool.name)),
                })).collect::<Vec<_>>(),
            })
        }).collect::<Vec<_>>(),
        "device": local.iter().map(|name| json!({
            "name": name,
            "enabled": agent.device_mcp.0.contains(name),
            "declared": declared.contains(name),
        })).collect::<Vec<_>>(),
        "secrets": secrets.iter().map(|secret| json!({ "id": secret.id, "name": secret.name })).collect::<Vec<_>>(),
    }))
}

async fn agents_of(workspace: &Workspace) -> laravel::Result<Vec<Agent>> {
    Agent::query().filter(Agent::workspace_id.eq(workspace.id)).get().await
}

pub(crate) fn trimmed(model: Option<String>) -> Option<String> {
    model
        .map(|model| model.trim().to_owned())
        .filter(|model| !model.is_empty())
}

pub(crate) fn field_of(refusal: &AgentError) -> &'static str {
    match refusal {
        AgentError::InvalidName | AgentError::NameTaken => "name",
        AgentError::KitTaken => "kit",
        AgentError::RootOutside => "root",
        AgentError::InvalidModel => "model",
        AgentError::DescriptionTooLong(_) => "description",
        AgentError::InstructionsTooLong(_) => "instructions",
        AgentError::AboveCap(_) => "autonomy",
        AgentError::CliMissing(_) | AgentError::CliLoggedOut(_) => "cli",
        _ => "form",
    }
}
