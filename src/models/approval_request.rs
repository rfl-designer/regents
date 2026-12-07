use std::collections::HashMap;

use laravel::db::Json;
use laravel::model::{BelongsTo, Relation as _, model};
use laravel::time::Timestamp;
use regents_protocol::run::ApprovalAction;
use serde::{Deserialize, Serialize};

use crate::models::{
    Agent, Channel, ChannelVisibility, ConversationKind, Device, DeviceGrant, DirectInfo, Kit, Message, Run,
    conversation_label,
};

#[model]
pub struct ApprovalRequest {
    pub id: i64,
    pub run_id: i64,
    pub message_id: i64,
    pub key: String,
    pub part_index: Option<i32>,
    pub kind: ApprovalKind,
    pub action: Json<ApprovalAction>,
    pub cli_reason: Option<String>,
    #[default]
    pub session_rules: Json<Vec<String>>,
    #[default]
    pub state: ApprovalState,
    pub scope: Option<ApprovalScope>,
    pub decided_by_member_id: Option<i64>,
    pub decided_by_name: Option<String>,
    pub decided_at: Option<Timestamp>,
    pub rejection_reason: Option<String>,
    pub expires_at: Timestamp,
    pub device_name: String,
    pub root: String,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub run: BelongsTo<Run>,
    #[belongs_to]
    pub message: BelongsTo<Message>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalKind {
    Command,
    Edit,
    Tool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalState {
    Pending,
    Approved,
    Rejected,
    Expired,
    Cancelled,
}

impl ApprovalState {
    pub fn is_terminal(self) -> bool {
        self != Self::Pending
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum ApprovalScope {
    Once,
    Run,
}

/// What the payload of an `ApprovalRequest` needs besides the row: the `Agent`, the `Channel`, the `DeviceGrant` and the
/// owner of the `Device`. `direct` is set when the `Channel` is a `DirectMessage`.
pub struct ApprovalContext {
    pub agent: Agent,
    pub channel: Channel,
    pub direct: Option<DirectInfo>,
    pub grant: DeviceGrant,
    pub owner_user_id: i64,
    pub owner_name: String,
}

impl ApprovalContext {
    async fn from_parts(agent: Agent, channel: Channel) -> laravel::Result<Self> {
        let grant = DeviceGrant::clone(&agent.device_grant);
        let owner = &grant.device.user;
        let direct = match channel.kind {
            ConversationKind::Direct => Some(DirectInfo::of(&channel).await?),
            ConversationKind::Channel | ConversationKind::Thread => None,
        };

        Ok(Self {
            channel,
            direct,
            owner_user_id: owner.id,
            owner_name: owner.name.clone(),
            grant,
            agent,
        })
    }

    pub async fn of_run(run: &Run) -> laravel::Result<Self> {
        let agent = Agent::query()
            .with(Agent::device_grant.with(DeviceGrant::device.with(Device::user)))
            .filter(Agent::id.eq(run.agent_id))
            .first_or_fail()
            .await?;
        let channel = Channel::find_or_fail(run.channel_id).await?;

        Self::from_parts(agent, channel).await
    }

    pub async fn of_runs(runs: &[&Run]) -> laravel::Result<HashMap<i64, Self>> {
        if runs.is_empty() {
            return Ok(HashMap::new());
        }
        let agent_ids: Vec<i64> = runs.iter().map(|run| run.agent_id).collect();
        let channel_ids: Vec<i64> = runs.iter().map(|run| run.channel_id).collect();
        let agents: HashMap<i64, Agent> = Agent::query()
            .with(Agent::device_grant.with(DeviceGrant::device.with(Device::user)))
            .filter(Agent::id.is_in(&agent_ids))
            .get()
            .await?
            .into_iter()
            .map(|agent| (agent.id, agent))
            .collect();
        let channels: HashMap<i64, Channel> = Channel::query()
            .filter(Channel::id.is_in(&channel_ids))
            .get()
            .await?
            .into_iter()
            .map(|channel| (channel.id, channel))
            .collect();

        let mut contexts = HashMap::with_capacity(runs.len());
        for run in runs {
            if contexts.contains_key(&run.id) {
                continue;
            }
            let agent = agents
                .get(&run.agent_id)
                .cloned()
                .ok_or_else(|| laravel::Error::msg("missing agent for run"))?;
            let channel = channels
                .get(&run.channel_id)
                .cloned()
                .ok_or_else(|| laravel::Error::msg("missing channel for run"))?;
            contexts.insert(run.id, Self::from_parts(agent, channel).await?);
        }

        Ok(contexts)
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApprovalAgent {
    pub id: i64,
    pub name: String,
    pub kit: Kit,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApprovalChannel {
    pub id: i64,
    pub name: String,
}

/// The `ApprovalRequest` as the stream and the conversation show it to one viewer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ApprovalPayload {
    pub id: i64,
    pub run_id: i64,
    pub message_id: i64,
    pub agent: ApprovalAgent,
    pub part_index: Option<i32>,
    pub kind: ApprovalKind,
    pub action: ApprovalAction,
    pub cli_reason: Option<String>,
    pub session_rules: Vec<String>,
    pub state: ApprovalState,
    pub scope: Option<ApprovalScope>,
    pub decided_by: Option<String>,
    pub decided_at: Option<Timestamp>,
    pub rejection_reason: Option<String>,
    pub expires_at: Timestamp,
    pub device_name: String,
    pub root: String,
    pub owner_name: String,
    pub channel: Option<ApprovalChannel>,
    pub conversation_label: String,
    pub conversation_kind: ConversationKind,
    pub can_decide: bool,
}

impl ApprovalPayload {
    /// `participates` tells whether `user_id` is in the `Channel` of the `Run`. The owner of the `Device` always decides; the
    /// others decide only while the `DeviceGrant` does not lock the approvals.
    pub fn for_viewer(approval: &ApprovalRequest, context: &ApprovalContext, user_id: i64, participates: bool) -> Self {
        let owner = user_id == context.owner_user_id;
        let hidden = owner && !participates && context.channel.visibility == ChannelVisibility::Private;
        // A `DirectMessage` with an `Agent` has one `Member`, so a participating viewer is that `Member`.
        let viewer_member_id = context
            .direct
            .iter()
            .flat_map(|direct| &direct.members)
            .find(|_| participates)
            .map_or(0, |member| member.id);

        Self {
            id: approval.id,
            run_id: approval.run_id,
            message_id: approval.message_id,
            agent: ApprovalAgent {
                id: context.agent.id,
                name: context.agent.name.clone(),
                kit: context.agent.kit(),
            },
            part_index: approval.part_index,
            kind: approval.kind,
            action: approval.action.0.clone(),
            cli_reason: approval.cli_reason.clone(),
            session_rules: approval.session_rules.0.clone(),
            state: approval.state,
            scope: approval.scope,
            decided_by: approval.decided_by_name.clone(),
            decided_at: approval.decided_at,
            rejection_reason: approval.rejection_reason.clone(),
            expires_at: approval.expires_at,
            device_name: approval.device_name.clone(),
            root: approval.root.clone(),
            owner_name: context.owner_name.clone(),
            channel: (!hidden).then(|| ApprovalChannel {
                id: context.channel.id,
                name: context.channel.name.clone(),
            }),
            conversation_label: match (hidden, context.channel.kind) {
                (true, ConversationKind::Channel) => "Channel privado".to_owned(),
                _ => conversation_label(
                    &context.channel,
                    &context.channel,
                    viewer_member_id,
                    context.direct.as_ref(),
                ),
            },
            conversation_kind: context.channel.kind,
            can_decide: approval.state == ApprovalState::Pending
                && (owner || (!context.grant.approvals_locked && participates)),
        }
    }
}
