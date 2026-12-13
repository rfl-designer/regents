use laravel::db;
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::attention::{Attention, AttentionItem};
use crate::actions::direct_messages::agent_directs;
use crate::actions::dnd_summary::{self, DndSummary};
use crate::actions::mentions::handle_of;
use crate::actions::notification_levels::plain_levels;
use crate::actions::read_markers::{mention_counts, unread_counts};
use crate::actions::runs::activities;
use crate::actions::tasks::WaitingTask;
use crate::features::Features;
use crate::http::current_member::CurrentMember;
use crate::http::onboarding::Onboarding;
use crate::models::{
    Agent, AgentActivity, AgentCli, ApprovalPayload, Channel, ChannelParticipant, ChannelVisibility, ConversationKind,
    Device, DeviceGrant, DeviceState, DirectInfo, Kit, Member, MemberRole, NotificationLevel, PushSubscription,
    Workspace,
};

#[derive(Serialize)]
pub struct Shell {
    workspace: WorkspaceItem,
    workspaces: Vec<WorkspaceItem>,
    member: MemberItem,
    channels: Vec<ChannelItem>,
    direct_messages: Vec<DirectItem>,
    agents: Vec<AgentItem>,
    attention: Vec<ApprovalPayload>,
    waiting_tasks: Vec<WaitingTask>,
    /// The other entries of "Atenção imediata": mentions, `DirectMessage`s, `Run`s that ended badly and `Budget`s.
    attention_items: Vec<AttentionItem>,
    /// How many entries "Atenção imediata" has in every `Workspace` of the `User`: the number of the title and the badge.
    attention_total: i64,
    attention_by_workspace: Vec<WorkspaceAttention>,
    /// The `User` owns a `Device` and no browser of theirs takes push: the fixed notice "Ativar notificações".
    enable_notifications: bool,
    /// The active `Routine`s of the `Workspace` whose destination the `Member` sees.
    routine_count: i64,
    /// Whether the `DoNotDisturb` of the `User` holds now: the moon of the shell.
    do_not_disturb: bool,
    /// A manual `DoNotDisturb` period holds now: the avatar menu offers "Desligar".
    do_not_disturb_manual: bool,
    /// The sidebar offers "Silenciar" for a time (`FEATURE_CHANNEL_MUTE`).
    channel_mute: bool,
    channel_files: bool,
    recent_searches: bool,
    /// The "Detalhes do Run" panel offers "Copiar detalhes" (`FEATURE_RUN_COPY`).
    run_copy: bool,
    /// What arrived while the last `DoNotDisturb` period held; null when none ended in 24 h, when it holds now, or
    /// when nothing arrived (`FEATURE_DND_SUMMARY`).
    dnd_summary: Option<DndSummary>,
    /// The first-use guide, only for the `Owner` and while a step is left.
    onboarding: Option<Onboarding>,
}

#[derive(Serialize)]
struct WorkspaceAttention {
    workspace_id: i64,
    count: i64,
}

#[derive(Serialize)]
struct WorkspaceItem {
    id: i64,
    name: String,
    /// The zone the schedules and the `Budget` windows turn in.
    timezone: String,
}

#[derive(Serialize)]
struct MemberItem {
    id: i64,
    name: String,
    /// What others write after `@` to mention this `Member`.
    handle: String,
    role: MemberRole,
}

#[derive(Serialize)]
struct ChannelItem {
    id: i64,
    name: String,
    visibility: ChannelVisibility,
    unread_count: i64,
    /// The unread `Message`s that mention this `Member`.
    mention_count: i64,
    notification_level: NotificationLevel,
    /// When the silence ends; null for a permanent one or no silence.
    muted_until: Option<Timestamp>,
}

#[derive(Serialize)]
struct DirectItem {
    id: i64,
    direct: DirectInfo,
    unread_count: i64,
    mention_count: i64,
    notification_level: NotificationLevel,
    /// When the silence ends; null for a permanent one or no silence.
    muted_until: Option<Timestamp>,
}

#[derive(Serialize)]
struct AgentItem {
    id: i64,
    name: String,
    cli: AgentCli,
    kit: Kit,
    paused: bool,
    activity: AgentActivity,
    /// `None` for the `Maestro` before it is bound to a `Device`.
    device: Option<AgentDevice>,
    root_name: String,
    direct_message_id: Option<i64>,
}

#[derive(Serialize)]
struct AgentDevice {
    id: i64,
    name: String,
    state: DeviceState,
}

impl AgentItem {
    fn new(agent: Agent, activity: AgentActivity, direct_message_id: Option<i64>) -> Self {
        let root_name = agent
            .root
            .rsplit('/')
            .find(|part| !part.is_empty())
            .unwrap_or("/")
            .to_owned();
        let device = agent.device_grant.as_ref().map(|grant| AgentDevice {
            id: grant.device.id,
            name: grant.device.name.clone(),
            state: grant.device.state,
        });

        Self {
            id: agent.id,
            kit: agent.kit(),
            paused: agent.is_paused(),
            cli: agent.cli,
            device,
            root_name,
            direct_message_id,
            name: agent.name,
            activity,
        }
    }
}

impl From<Workspace> for WorkspaceItem {
    fn from(workspace: Workspace) -> Self {
        Self {
            id: workspace.id,
            name: workspace.name,
            timezone: workspace.timezone,
        }
    }
}

pub async fn shell_props(current: &CurrentMember) -> laravel::Result<Shell> {
    let workspaces = Workspace::query()
        .has_where(
            Workspace::members,
            Member::user_id.eq(current.user.id) & Member::removed_at.is_null(),
        )
        .order_by(Workspace::id)
        .get()
        .await?;
    let unread = unread_counts(current.member.id).await?;
    let mentions = mention_counts(
        current.member.id,
        &handle_of(&current.user.name, &current.user.email, current.member.id),
    )
    .await?;
    let participating = ChannelParticipant::member_id.eq(current.member.id);
    let channels = Channel::query()
        .has_where(Channel::participants, participating.clone())
        .filter(Channel::kind.eq(ConversationKind::Channel))
        .order_by(Channel::name)
        .get()
        .await?;
    let participating_directs = Channel::query()
        .has_where(Channel::participants, participating)
        .filter(Channel::kind.eq(ConversationKind::Direct))
        .order_by(Channel::updated_at.desc())
        .get()
        .await?;
    let levels = plain_levels(
        &current.member,
        &channels.iter().chain(&participating_directs).collect::<Vec<_>>(),
    )
    .await?;
    let mut direct_messages = Vec::new();
    for direct in participating_directs.iter().filter(|direct| direct.last_sequence > 0) {
        direct_messages.push(DirectItem {
            id: direct.id,
            direct: DirectInfo::of(direct).await?,
            unread_count: unread.get(&direct.id).copied().unwrap_or(0),
            mention_count: mentions.get(&direct.id).copied().unwrap_or(0),
            notification_level: levels[&direct.id].level,
            muted_until: levels[&direct.id].until,
        });
    }
    let mut agents = Agent::query()
        .with(Agent::device_grant.with(DeviceGrant::device))
        .filter(Agent::workspace_id.eq(current.workspace.id) & Agent::active())
        .get()
        .await?;
    agents.sort_by(|a, b| a.is_paused().cmp(&b.is_paused()).then_with(|| a.name.cmp(&b.name)));
    let activities = activities(current.workspace.id).await?;
    let agent_directs = agent_directs(&current.member).await?;
    let mut here = Attention::default();
    let mut attention_by_workspace = Vec::new();
    let memberships = Member::query()
        .filter(Member::user_id.eq(current.user.id) & Member::removed_at.is_null())
        .order_by(Member::workspace_id)
        .get()
        .await?;
    for member in &memberships {
        let attention = Attention::of(member, &current.user).await?;
        attention_by_workspace.push(WorkspaceAttention {
            workspace_id: member.workspace_id,
            count: attention.count(),
        });
        if member.id == current.member.id {
            here = attention;
        }
    }
    let attention_total = attention_by_workspace.iter().map(|entry| entry.count).sum();
    let enable_notifications = Device::query()
        .filter(Device::user_id.eq(current.user.id))
        .exists()
        .await?
        && !PushSubscription::query()
            .filter(PushSubscription::user_id.eq(current.user.id))
            .exists()
            .await?;
    let (workspace_id, member_id) = (current.workspace.id, current.member.id);
    let routine_count = db::query!(
        "SELECT count(*) FROM routines JOIN channels ON channels.id = routines.channel_id
         WHERE routines.workspace_id = {workspace_id} AND routines.paused_at IS NULL
           AND ((channels.kind = 'channel' AND channels.visibility = 'public')
                OR channels.id IN (SELECT channel_id FROM channel_participants WHERE member_id = {member_id}))"
    )
    .scalar::<i64>()
    .await?
    .unwrap_or(0);

    let timezone = current.user.effective_timezone().await?;
    let now = laravel::now().timestamp();
    let do_not_disturb = current.user.do_not_disturb(timezone.clone()).holds(now);
    let do_not_disturb_manual = current.user.dnd_until.is_some_and(|until| until > now);
    let config = laravel::config();
    let features = config.section::<Features>();
    let dnd_summary = match features.dnd_summary {
        true => dnd_summary::of(&current.user, timezone).await?,
        false => None,
    };

    Ok(Shell {
        workspace: current.workspace.clone().into(),
        workspaces: workspaces.into_iter().map(Into::into).collect(),
        member: MemberItem {
            id: current.member.id,
            handle: handle_of(&current.user.name, &current.user.email, current.member.id),
            name: current.user.name.clone(),
            role: current.member.role,
        },
        channels: channels
            .into_iter()
            .map(|channel| ChannelItem {
                id: channel.id,
                name: channel.name,
                visibility: channel.visibility,
                unread_count: unread.get(&channel.id).copied().unwrap_or(0),
                mention_count: mentions.get(&channel.id).copied().unwrap_or(0),
                notification_level: levels[&channel.id].level,
                muted_until: levels[&channel.id].until,
            })
            .collect(),
        direct_messages,
        agents: agents
            .into_iter()
            .map(|agent| {
                let activity = activities.get(&agent.id).copied().unwrap_or(AgentActivity::Idle);
                let direct_message_id = agent_directs.get(&agent.id).copied();
                AgentItem::new(agent, activity, direct_message_id)
            })
            .collect(),
        attention: here.approvals,
        waiting_tasks: here.waiting_tasks,
        attention_items: here.items,
        attention_total,
        attention_by_workspace,
        enable_notifications,
        routine_count,
        do_not_disturb,
        do_not_disturb_manual,
        channel_mute: features.channel_mute,
        channel_files: features.channel_files,
        recent_searches: features.recent_searches,
        run_copy: features.run_copy,
        dnd_summary,
        onboarding: Onboarding::of(current).await?,
    })
}
