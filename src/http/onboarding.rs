use laravel::db;
use laravel::time::ToSpan;
use serde::Serialize;
use serde_json::Value;

use crate::config::services::Instance;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::{device_installers, invitations};
use crate::models::{
    Agent, AgentChannelParticipant, Device, DeviceGrant, DevicePlatform, DeviceState, Invitation, InvitationStatus,
    Member, MemberRole, OnboardingStep, PairingRequest, User,
};
use crate::support::tokens::format_user_code;

/// The first-use guide of the `Owner`: the facts of each step. What blocks what, and the texts, live in the page.
#[derive(Serialize)]
pub struct Onboarding {
    /// The `Owner` hid the guide: the Triagem keeps one line for the steps that are left.
    hidden: bool,
    steps: Vec<Step>,
    /// The `Device`s of the `Owner` that a `DeviceGrant` can take.
    devices: Vec<OwnDevice>,
    vps: Option<Vps>,
    pair_command: String,
    invitations: Vec<Value>,
    general_channel_id: Option<i64>,
    agent: Option<FirstAgent>,
}

#[derive(Serialize)]
struct Step {
    id: OnboardingStep,
    done: bool,
    deferred: bool,
}

#[derive(Serialize)]
struct OwnDevice {
    id: i64,
    name: String,
    state: DeviceState,
    /// False between the approval and the first connection of the daemon.
    connected_once: bool,
    roots: Vec<String>,
}

/// The host of this instance, which the installer offers as a `Device`.
#[derive(Serialize)]
struct Vps {
    host: String,
    request: Option<VpsRequest>,
}

#[derive(Serialize)]
struct VpsRequest {
    user_code: String,
    platform: DevicePlatform,
}

#[derive(Serialize)]
struct FirstAgent {
    id: i64,
    name: String,
    in_general: bool,
}

impl Onboarding {
    /// `None` for whoever is not an `Owner`, and when the guide is hidden with nothing left to do.
    pub async fn of(current: &CurrentMember) -> laravel::Result<Option<Self>> {
        if current.member.role != MemberRole::Owner {
            return Ok(None);
        }
        let workspace = &current.workspace;
        let devices = Device::query()
            .filter(Device::user_id.eq(current.user.id) & Device::state.ne(DeviceState::Revoked))
            .order_by(Device::id)
            .get()
            .await?;
        let host = host_for(&current.user).await?;
        let vps_device = match &host {
            Some(host) => device_of_host(host, &devices).await?,
            None => None,
        };
        let granted = DeviceGrant::query()
            .filter(DeviceGrant::workspace_id.eq(workspace.id) & DeviceGrant::revoked_at.is_null())
            .exists()
            .await?;
        let agent = first_agent(current).await?;
        let all_invitations = invitations::of_workspace(workspace.id).await?;
        let status = |invitation: &Invitation| invitation.status(laravel::now());
        let invited = all_invitations.iter().any(|invitation| {
            matches!(
                status(invitation),
                InvitationStatus::Pending | InvitationStatus::Accepted
            )
        });
        let others = Member::query()
            .filter(
                Member::workspace_id.eq(workspace.id) & Member::id.ne(current.member.id) & Member::removed_at.is_null(),
            )
            .exists()
            .await?;
        let ran = has_completed_run(workspace.id).await?;

        let deferred = &workspace.onboarding_deferred.0;
        let steps: Vec<Step> = [
            (OnboardingStep::Vps, vps_device.is_some()),
            (
                OnboardingStep::Device,
                devices.iter().any(|device| Some(device.id) != vps_device),
            ),
            (OnboardingStep::Grant, granted),
            (OnboardingStep::Agent, agent.is_some()),
            (OnboardingStep::Invitation, invited || others),
            (OnboardingStep::Run, ran),
        ]
        .into_iter()
        .filter(|(id, _)| *id != OnboardingStep::Vps || host.is_some())
        .map(|(id, done)| Step {
            id,
            done,
            deferred: !done && deferred.contains(&id),
        })
        .collect();
        let hidden = workspace.onboarding_hidden_at.is_some();
        if hidden && steps.iter().all(|step| step.done) {
            return Ok(None);
        }
        let vps = match host {
            Some(host) => Some(Vps {
                request: pending_request(&host).await?,
                host,
            }),
            None => None,
        };

        Ok(Some(Self {
            hidden,
            steps,
            devices: devices
                .into_iter()
                .map(|device| OwnDevice {
                    id: device.id,
                    name: device.name,
                    state: device.state,
                    connected_once: device.last_connected_at.is_some(),
                    roots: device.roots.0,
                })
                .collect(),
            vps,
            pair_command: device_installers::command(),
            invitations: all_invitations
                .iter()
                .filter(|invitation| {
                    matches!(
                        status(invitation),
                        InvitationStatus::Pending | InvitationStatus::Expired
                    )
                })
                .map(|invitation| invitations::summary(&current.member, invitation))
                .collect(),
            general_channel_id: workspace.default_channel_id,
            agent,
        }))
    }
}

/// Whether an `Agent` of the `Workspace` already finished a `Run`: the end of the path, and what lets the guide hide.
pub async fn has_completed_run(workspace_id: i64) -> laravel::Result<bool> {
    let ran = db::query!(
        "SELECT EXISTS (SELECT 1 FROM runs JOIN channels ON channels.id = runs.channel_id
                        WHERE channels.workspace_id = {workspace_id} AND runs.status = 'completed')"
    )
    .scalar::<bool>()
    .await?;

    Ok(ran.unwrap_or(false))
}

/// The host that the installer recorded, only for the first `User`: the one who installed the instance.
async fn host_for(user: &User) -> laravel::Result<Option<String>> {
    let Some(host) = laravel::config().section::<Instance>().host() else {
        return Ok(None);
    };
    let first = User::query().order_by(User::id).first().await?;

    Ok(first.filter(|first| first.id == user.id).map(|_| host))
}

/// The `Device` that this host became, by the name that its daemon gave when it asked for the pairing.
async fn device_of_host(host: &str, devices: &[Device]) -> laravel::Result<Option<i64>> {
    let request = PairingRequest::query()
        .filter(
            PairingRequest::hostname.eq(host)
                & PairingRequest::device_id.is_in(devices.iter().map(|device| device.id).collect::<Vec<_>>()),
        )
        .order_by(PairingRequest::id.desc())
        .first()
        .await?;

    Ok(request.and_then(|request| request.device_id))
}

async fn pending_request(host: &str) -> laravel::Result<Option<VpsRequest>> {
    let oldest = laravel::now().timestamp() - PairingRequest::LIFETIME_MINUTES.minutes();
    let request = PairingRequest::query()
        .filter(
            PairingRequest::hostname.eq(host)
                & PairingRequest::approved_at.is_null()
                & PairingRequest::created_at.gt(oldest),
        )
        .order_by(PairingRequest::id.desc())
        .first()
        .await?;

    Ok(request.map(|request| VpsRequest {
        user_code: format_user_code(&request.user_code),
        platform: request.platform,
    }))
}

/// The `Agent` to mention in the first `Run`: one that is already in the general `Channel`, when there is one. The
/// `Maestro` counts only once it has a `Device`, and after the `Agents` of the `Owner`: unbound, it never runs.
async fn first_agent(current: &CurrentMember) -> laravel::Result<Option<FirstAgent>> {
    let mut agents: Vec<Agent> = Agent::query()
        .filter(Agent::workspace_id.eq(current.workspace.id) & Agent::active())
        .order_by(Agent::id)
        .get()
        .await?
        .into_iter()
        .filter(|agent| !agent.is_maestro || agent.device_grant_id.is_some())
        .collect();
    agents.sort_by_key(|agent| agent.is_maestro);
    let in_general: Vec<i64> = match current.workspace.default_channel_id {
        Some(channel_id) => AgentChannelParticipant::query()
            .filter(AgentChannelParticipant::channel_id.eq(channel_id))
            .get()
            .await?
            .iter()
            .map(|participant| participant.agent_id)
            .collect(),
        None => Vec::new(),
    };
    let ready = agents
        .iter()
        .find(|agent| in_general.contains(&agent.id) && !agent.is_paused())
        .or(agents.first());

    Ok(ready.map(|agent| FirstAgent {
        id: agent.id,
        name: agent.name.clone(),
        in_general: in_general.contains(&agent.id),
    }))
}
