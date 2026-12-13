use std::collections::HashMap;

use laravel::db::Json;
use laravel::model::{BelongsTo, Relation as _, model};
use laravel::time::Timestamp;
use regents_protocol::run::ApprovalAction;
use serde::{Deserialize, Serialize};

use crate::models::{
    Agent, Channel, ChannelVisibility, ConversationKind, Device, DeviceGrant, DirectInfo, Kit, Message, Run, Task,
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
    /// When the push of the last 10 minutes was claimed.
    pub reminded_at: Option<Timestamp>,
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

/// What the payload of an `ApprovalRequest` needs besides the row: the `Agent`, the root conversation of the `Run`, the
/// `DeviceGrant` and the owner of the `Device`. `conversation` is the `Channel` of the `Run` itself: a `Thread` when the
/// `Run` is in one, and then `channel` is its root. `direct` is set when the root is a `DirectMessage`.
pub struct ApprovalContext {
    pub agent: Agent,
    pub channel: Channel,
    pub conversation: Channel,
    pub task_id: Option<i64>,
    pub direct: Option<DirectInfo>,
    pub grant: DeviceGrant,
    pub owner_user_id: i64,
    pub owner_name: String,
}

impl ApprovalContext {
    /// The owner of the `Device` decides always; the others decide only while the `DeviceGrant` does not lock the
    /// approvals and they are in the `Channel`.
    pub fn decides(&self, user_id: i64, participates: bool) -> bool {
        user_id == self.owner_user_id || (!self.grant.approvals_locked && participates)
    }

    async fn from_parts(
        agent: Agent,
        grant: DeviceGrant,
        conversation: Channel,
        root: Channel,
    ) -> laravel::Result<Self> {
        let owner = &grant.device.user;
        let direct = match root.kind {
            ConversationKind::Direct => Some(DirectInfo::of(&root).await?),
            ConversationKind::Channel | ConversationKind::Thread => None,
        };

        let task_id = match conversation.is_task_thread() {
            true => Task::query()
                .filter(Task::channel_id.eq(conversation.id))
                .first()
                .await?
                .map(|task| task.id),
            false => None,
        };

        Ok(Self {
            task_id,
            channel: root,
            conversation,
            direct,
            owner_user_id: owner.id,
            owner_name: owner.name.clone(),
            grant,
            agent,
        })
    }

    pub async fn of_run(run: &Run) -> laravel::Result<Self> {
        let agent = Agent::find_or_fail(run.agent_id).await?;
        let grant = Self::grants(&[run], std::slice::from_ref(&agent))
            .await?
            .remove(&run.id)
            .ok_or_else(|| laravel::Error::msg("missing device grant for run"))?;
        let conversation = Channel::find_or_fail(run.channel_id).await?;
        let root = match conversation.root_channel_id {
            Some(root_id) => Channel::find_or_fail(root_id).await?,
            None => conversation.clone(),
        };

        Self::from_parts(agent, grant, conversation, root).await
    }

    /// The `DeviceGrant` of each `Run`, with its `Device` and owner: the grant the `Run` started on, or the binding of
    /// its `Agent` while it has not started.
    async fn grants(runs: &[&Run], agents: &[Agent]) -> laravel::Result<HashMap<i64, DeviceGrant>> {
        let grant_of: HashMap<i64, i64> = runs
            .iter()
            .filter_map(|run| {
                let agent = agents.iter().find(|agent| agent.id == run.agent_id)?;
                Some((run.id, run.grant_id(agent)?))
            })
            .collect();
        let ids: Vec<i64> = grant_of.values().copied().collect();
        let grants: HashMap<i64, DeviceGrant> = DeviceGrant::query()
            .with(DeviceGrant::device.with(Device::user))
            .filter(DeviceGrant::id.is_in(&ids))
            .get()
            .await?
            .into_iter()
            .map(|grant| (grant.id, grant))
            .collect();

        Ok(grant_of
            .into_iter()
            .filter_map(|(run_id, grant_id)| Some((run_id, grants.get(&grant_id)?.clone())))
            .collect())
    }

    pub async fn of_runs(runs: &[&Run]) -> laravel::Result<HashMap<i64, Self>> {
        if runs.is_empty() {
            return Ok(HashMap::new());
        }
        let agent_ids: Vec<i64> = runs.iter().map(|run| run.agent_id).collect();
        let channel_ids: Vec<i64> = runs.iter().map(|run| run.channel_id).collect();
        let loaded = Agent::query().filter(Agent::id.is_in(&agent_ids)).get().await?;
        let mut grants = Self::grants(runs, &loaded).await?;
        let agents: HashMap<i64, Agent> = loaded.into_iter().map(|agent| (agent.id, agent)).collect();
        let mut channels: HashMap<i64, Channel> = Channel::query()
            .filter(Channel::id.is_in(&channel_ids))
            .get()
            .await?
            .into_iter()
            .map(|channel| (channel.id, channel))
            .collect();
        let root_ids: Vec<i64> = channels
            .values()
            .filter_map(|channel| channel.root_channel_id)
            .collect();
        channels.extend(
            Channel::query()
                .filter(Channel::id.is_in(&root_ids))
                .get()
                .await?
                .into_iter()
                .map(|channel| (channel.id, channel)),
        );

        let mut contexts = HashMap::with_capacity(runs.len());
        for run in runs {
            if contexts.contains_key(&run.id) {
                continue;
            }
            let agent = agents
                .get(&run.agent_id)
                .cloned()
                .ok_or_else(|| laravel::Error::msg("missing agent for run"))?;
            let conversation = channels
                .get(&run.channel_id)
                .cloned()
                .ok_or_else(|| laravel::Error::msg("missing channel for run"))?;
            let root = channels
                .get(&conversation.root_id())
                .cloned()
                .ok_or_else(|| laravel::Error::msg("missing root channel for run"))?;
            let grant = grants
                .remove(&run.id)
                .ok_or_else(|| laravel::Error::msg("missing device grant for run"))?;
            contexts.insert(run.id, Self::from_parts(agent, grant, conversation, root).await?);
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
    pub thread_id: Option<i64>,
    pub thread_parent_message_id: Option<i64>,
    /// The conversation is the `Thread` of this `Task`.
    pub task_id: Option<i64>,
    pub can_decide: bool,
}

impl ApprovalPayload {
    /// `participates` tells whether `user_id`, the user of `viewer_member_id`, is in the `Channel` of the `Run`. The owner
    /// of the `Device` always decides; the others decide only while the `DeviceGrant` does not lock the approvals.
    pub fn for_viewer(
        approval: &ApprovalRequest,
        context: &ApprovalContext,
        user_id: i64,
        viewer_member_id: i64,
        participates: bool,
    ) -> Self {
        let owner = user_id == context.owner_user_id;
        let hidden = owner && !participates && context.channel.visibility == ChannelVisibility::Private;

        let thread =
            (!hidden && context.conversation.kind == ConversationKind::Thread).then_some(&context.conversation);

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
                    &context.conversation,
                    &context.channel,
                    viewer_member_id,
                    context.direct.as_ref(),
                ),
            },
            conversation_kind: context.channel.kind,
            thread_id: thread.map(|thread| thread.id),
            thread_parent_message_id: thread.and_then(|thread| thread.parent_message_id),
            task_id: context.task_id.filter(|_| !hidden),
            can_decide: approval.state == ApprovalState::Pending && context.decides(user_id, participates),
        }
    }
}
