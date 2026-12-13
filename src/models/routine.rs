use laravel::auth::{Access, Authorizable, policy};
use laravel::db::Json;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{
    Agent, AgentChannelParticipant, Channel, ChannelParticipant, ChannelVisibility, ConversationKind, Member,
    MemberRole, Notice, Run, RunCause, RunStatus,
};

/// A scheduled instruction for one `Agent`, run in a new `Thread` of a `Channel` or `DirectMessage` at each hour of `cron`.
#[model]
pub struct Routine {
    pub id: i64,
    pub workspace_id: i64,
    pub name: String,
    /// Markdown, up to 8 KB.
    pub instruction: String,
    pub agent_id: i64,
    /// The root conversation that holds the `Thread`s of the `Firing`s.
    pub channel_id: i64,
    /// Five fields, read in the timezone of the `Workspace`.
    pub cron: String,
    pub creator_member_id: i64,
    /// The `Member` who last saved the `Routine`, when it was edited. The origin of its `Firing`s in place of the creator.
    pub editor_member_id: Option<i64>,
    pub paused_at: Option<Timestamp>,
    pub pause_reason: Option<String>,
    /// The next hour a tick turns into a `Firing`. A paused `Routine` keeps a stale one until it resumes.
    pub next_at: Timestamp,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to(foreign_key = "creator_member_id")]
    pub creator: BelongsTo<Member>,
}

impl Routine {
    pub fn is_paused(&self) -> bool {
        self.paused_at.is_some()
    }

    /// Whether `member` edits, pauses, resumes, runs and deletes it: its creator, an `Owner` or an `Admin`.
    pub fn is_managed_by(&self, member: &Member) -> bool {
        self.creator_member_id == member.id || matches!(member.role, MemberRole::Owner | MemberRole::Admin)
    }
}

impl Authorizable for Member {}

pub struct RoutinePolicy;

/// Who does what with a `Routine`. A `Member` sees it when they see its destination, and the `DirectMessage` of a
/// `Routine` is private to the people in it. What the `Member` may not see answers 404, like the sibling routes.
#[policy]
impl RoutinePolicy {
    pub async fn view(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        Self::sees_routine(member, routine).await
    }

    /// Anyone who sees the destination, when the `Agent` takes part in it: in the `Channel`, or the one of the `DirectMessage`.
    pub async fn create(member: &Member, destination: &Channel, agent: &Agent) -> laravel::Result<Access> {
        if !Self::sees(member, destination).await? {
            return Ok(Access::deny_as_not_found());
        }
        let takes_part = AgentChannelParticipant::query()
            .filter(
                AgentChannelParticipant::channel_id.eq(destination.id) & AgentChannelParticipant::agent_id.eq(agent.id),
            )
            .exists()
            .await?;

        Ok(if takes_part {
            Access::allow()
        } else {
            Access::deny("Este Agent não participa do destino escolhido.")
        })
    }

    pub async fn update(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        Self::manages(member, routine).await
    }

    pub async fn delete(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        Self::manages(member, routine).await
    }

    pub async fn pause(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        Self::manages(member, routine).await
    }

    pub async fn resume(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        Self::manages(member, routine).await
    }

    pub async fn run_now(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        Self::manages(member, routine).await
    }
}

impl RoutinePolicy {
    async fn sees_routine(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        let destination = Channel::find_or_fail(routine.channel_id).await?;

        Ok(if Self::sees(member, &destination).await? {
            Access::allow()
        } else {
            Access::deny_as_not_found()
        })
    }

    /// The creator, an `Owner` or an `Admin`, among those who see the `Routine`.
    async fn manages(member: &Member, routine: &Routine) -> laravel::Result<Access> {
        let seen = Self::sees_routine(member, routine).await?;
        if !seen.allowed() {
            return Ok(seen);
        }

        Ok(if routine.is_managed_by(member) {
            Access::allow()
        } else {
            Access::deny("Só quem criou a Routine, um Owner ou um Admin pode alterá-la.")
        })
    }

    /// A public `Channel` of the `Workspace`, or a conversation the `Member` participates in. A `Thread` is no destination.
    async fn sees(member: &Member, destination: &Channel) -> laravel::Result<bool> {
        if destination.workspace_id != member.workspace_id || destination.kind == ConversationKind::Thread {
            return Ok(false);
        }
        if destination.kind == ConversationKind::Channel && destination.visibility == ChannelVisibility::Public {
            return Ok(true);
        }

        ChannelParticipant::query()
            .filter(ChannelParticipant::channel_id.eq(destination.id) & ChannelParticipant::member_id.eq(member.id))
            .exists()
            .await
    }
}

/// One scheduled or manual occurrence of a `Routine`. It has a `Run`, or an `outcome` that says why it has none; its status
/// follows the `Run`, which is the only source.
#[model]
pub struct RoutineFiring {
    pub id: i64,
    pub routine_id: i64,
    pub run_id: Option<i64>,
    pub scheduled_at: Timestamp,
    #[default]
    pub manual: bool,
    pub outcome: Option<FiringOutcome>,
    pub reason: Option<String>,
    /// What the `reason` says as a kind and its values, when it has them: the page reads it in the language of the viewer.
    pub notice: Option<Json<Notice>>,
    pub created_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum FiringOutcome {
    /// Another `Firing` of the `Routine` was still pending or running.
    Skipped,
    /// The `Agent` could not take the trigger: its `Budget` was exhausted or its `DeviceGrant` revoked.
    Dropped,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum FiringStatus {
    /// Its `Run` is `Queued`.
    Pending,
    Running,
    Completed,
    Failed,
    Stopped,
    /// Its `Run` was cut by the `Budget` of the `Agent` or of its `DeviceGrant`.
    StoppedByBudget,
    Skipped,
    Dropped,
}

impl FiringStatus {
    pub fn of(firing: &RoutineFiring, run: Option<&Run>) -> Self {
        match (firing.outcome, run.map(|run| (run.status, run.cause))) {
            (Some(FiringOutcome::Skipped), _) => Self::Skipped,
            (Some(FiringOutcome::Dropped), _) => Self::Dropped,
            (None, Some((RunStatus::Queued, _)) | None) => Self::Pending,
            (None, Some((RunStatus::Running, _))) => Self::Running,
            (None, Some((RunStatus::Completed, _))) => Self::Completed,
            (None, Some((RunStatus::Failed | RunStatus::Interrupted, _))) => Self::Failed,
            (None, Some((RunStatus::Stopped, Some(RunCause::Budget)))) => Self::StoppedByBudget,
            (None, Some((RunStatus::Stopped, _))) => Self::Stopped,
        }
    }

    /// Pending or running: the `Routine` fires nothing else while a `Firing` is open.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}
