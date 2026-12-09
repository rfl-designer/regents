use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Agent, Channel, Member, Run, RunStatus};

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
    Skipped,
    Dropped,
}

impl FiringStatus {
    pub fn of(firing: &RoutineFiring, run: Option<&Run>) -> Self {
        match (firing.outcome, run.map(|run| run.status)) {
            (Some(FiringOutcome::Skipped), _) => Self::Skipped,
            (Some(FiringOutcome::Dropped), _) => Self::Dropped,
            (None, Some(RunStatus::Queued) | None) => Self::Pending,
            (None, Some(RunStatus::Running)) => Self::Running,
            (None, Some(RunStatus::Completed)) => Self::Completed,
            (None, Some(RunStatus::Failed | RunStatus::Interrupted)) => Self::Failed,
            (None, Some(RunStatus::Stopped)) => Self::Stopped,
        }
    }

    /// Pending or running: the `Routine` fires nothing else while a `Firing` is open.
    pub fn is_open(self) -> bool {
        matches!(self, Self::Pending | Self::Running)
    }
}
