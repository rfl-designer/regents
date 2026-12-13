use laravel::db::Json;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use regents_protocol::run::Part;
use serde::{Deserialize, Serialize};

use crate::models::{Agent, AgentCli, AutonomyLevel, Channel, Exhaustion, Message, Signal};

#[model]
pub struct Run {
    pub id: i64,
    pub agent_id: i64,
    pub channel_id: i64,
    pub message_id: i64,
    pub status: RunStatus,
    pub wait_reason: Option<WaitReason>,
    pub cause: Option<RunCause>,
    #[default]
    pub stopping: bool,
    /// The daemon refused the `Run` with `root_busy`: it waits for another `Run` of the `Device` to end.
    #[default]
    pub held: bool,
    pub error: Option<String>,
    /// The end of the native CLI's `stderr`, with the `AgentSecret` values the daemon already masked.
    pub stderr: Option<String>,
    pub agent_name: String,
    pub device_name: String,
    pub cli: AgentCli,
    pub model: Option<String>,
    pub root: Option<String>,
    /// The `Device` the `Run` went out to; `None` for a `Run` that never started.
    pub device_id: Option<i64>,
    /// The `DeviceGrant` of the `Agent` when the `Run` started; `None` before it starts, or when the grant was deleted.
    pub device_grant_id: Option<i64>,
    /// The `Member` the `Run` acts for (Spec 4.2). `None` with no origin; a removed `Member` reads as `None` too.
    pub origin_member_id: Option<i64>,
    /// The folder where the daemon started the CLI, from its `workdir` event.
    pub workdir: Option<String>,
    pub autonomy: Option<AutonomyLevel>,
    pub triggered_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub input_sequence: Option<i64>,
    /// The `AgentMemory` revision the input carried, or that the native session already held.
    pub memory_revision: Option<i32>,
    /// The revision of the `AgentInstructions` the native session holds after the input; 0 when it holds none.
    pub instructions_revision: Option<i32>,
    #[default]
    pub parts: Json<Vec<ProjectedPart>>,
    #[default]
    pub last_event_sequence: i64,
    /// The `Agent`s the final text mentions that the chain limit kept from running.
    #[default]
    pub blocked_mentions: Json<Vec<BlockedMention>>,
    /// The `McpServer`s that did not answer when the `Run` started.
    #[default]
    pub warnings: Json<Vec<String>>,
    /// The first `Run` of the chain of mentions that queued this one; `None` for a `Run` that a person asked for.
    pub cascade_id: Option<i64>,
    /// The `entry` of the `Task` when this `Run` was queued in its `Thread`.
    pub task_entry: Option<i32>,
    /// The `Routine` whose `Firing` opened this `Run`. The database keeps at most one of its `Run`s open.
    pub routine_id: Option<i64>,
    /// The `Run` that this one retries. Its input frames the new attempt when that `Run` started in the same `Session`.
    pub retry_of_id: Option<i64>,
    pub signal: Option<Signal>,
    pub signal_note: Option<String>,
    /// The `version` of the `Session` when the `Run` started.
    pub session_version: Option<i32>,
    pub resumed_session_id: Option<String>,
    pub session_start: Option<SessionStart>,
    #[default]
    pub first_in_session: bool,
    #[default]
    pub input_tokens: i64,
    #[default]
    pub cache_write_tokens: i64,
    #[default]
    pub cache_read_tokens: i64,
    #[default]
    pub output_tokens: i64,
    /// The `Budget` that cut the `Run`, with its numbers when the cut was asked.
    pub budget_cut: Option<Json<Box<Exhaustion>>>,
    pub exit_code: Option<i32>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
    #[belongs_to]
    pub message: BelongsTo<Message>,
}

impl Run {
    /// The `DeviceGrant` of the `Run`: the one it started with, or the binding of its `Agent` while it has not started. A
    /// `Run` that started on a grant that is gone has none, as if the grant were revoked.
    pub fn grant_id(&self, agent: &Agent) -> Option<i64> {
        if self.started_at.is_some() {
            self.device_grant_id
        } else {
            agent.device_grant_id
        }
    }
}

/// A `Part` of the protocol as the `Run` projection keeps it. `open` is `true` until the part closes or the `Run` ends.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProjectedPart {
    #[serde(flatten)]
    pub part: Part,
    pub open: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockedMention {
    pub agent_id: i64,
    pub name: String,
}

/// A `Message` that triggered a `Run`.
#[model]
pub struct RunTrigger {
    pub id: i64,
    pub run_id: i64,
    pub message_id: i64,
    pub created_at: Timestamp,

    #[belongs_to]
    pub run: BelongsTo<Run>,
    #[belongs_to]
    pub message: BelongsTo<Message>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunStatus {
    Queued,
    Running,
    Completed,
    Failed,
    Interrupted,
    Stopped,
}

impl RunStatus {
    pub fn is_terminal(self) -> bool {
        !matches!(self, Self::Queued | Self::Running)
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Interrupted => "interrupted",
            Self::Stopped => "stopped",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum WaitReason {
    SessionBusy,
    CapReached,
    DeviceOffline,
    RootBusy,
}

/// How the native session of a `Run` began.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum SessionStart {
    Resumed,
    Fresh,
    Reseeded,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum RunCause {
    Member,
    DeviceAway,
    ProcessLost,
    TaskMoved,
    TaskPaused,
    ColumnChanged,
    Budget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct RunTokens {
    pub input: i64,
    pub cache_write: i64,
    pub cache_read: i64,
    pub output: i64,
}

/// The `Run` as the stream, the conversation and the `Agent` page show it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunPayload {
    pub id: i64,
    pub message_id: i64,
    pub channel_id: i64,
    pub agent_id: i64,
    /// The CLI that wrote the reply, fixed when the `Run` starts.
    pub cli: AgentCli,
    pub status: RunStatus,
    pub wait_reason: Option<WaitReason>,
    pub stopping: bool,
    pub cause: Option<RunCause>,
    pub error: Option<String>,
    /// Only in a terminal status.
    pub tokens: Option<RunTokens>,
    /// The `Budget` that cut the `Run`, for the footer.
    pub budget: Option<Box<Exhaustion>>,
    pub triggered_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    /// The `Run` that this one retries, and its `Message` once [`RunPayload::with_retry`] read it.
    pub retry_of_id: Option<i64>,
    pub retry_of_message_id: Option<i64>,
    /// Why "Reexecutar" can never work for this `Run` again, for a `Run` that did not complete.
    pub retry_block: Option<RetryBlock>,
    pub pending_approvals: i64,
    pub blocked_mentions: Vec<BlockedMention>,
    pub warnings: Vec<String>,
    pub session_start: Option<SessionStart>,
    pub first_in_session: bool,
}

impl RunPayload {
    pub fn new(run: &Run, pending_approvals: i64) -> Self {
        Self {
            id: run.id,
            message_id: run.message_id,
            channel_id: run.channel_id,
            agent_id: run.agent_id,
            cli: run.cli,
            status: run.status,
            wait_reason: run.wait_reason,
            stopping: run.stopping,
            cause: run.cause,
            error: run.error.clone(),
            tokens: run.status.is_terminal().then_some(RunTokens {
                input: run.input_tokens,
                cache_write: run.cache_write_tokens,
                cache_read: run.cache_read_tokens,
                output: run.output_tokens,
            }),
            budget: run.budget_cut.as_ref().map(|cut| cut.0.clone()),
            triggered_at: run.triggered_at,
            started_at: run.started_at,
            finished_at: run.finished_at,
            retry_of_id: run.retry_of_id,
            retry_of_message_id: None,
            retry_block: None,
            pending_approvals,
            blocked_mentions: run.blocked_mentions.0.clone(),
            warnings: run.warnings.0.clone(),
            session_start: run.session_start,
            first_in_session: run.first_in_session,
        }
    }

    /// The same `Run` with what [`retry_outlooks`](crate::actions::run_retries::retry_outlooks) read about its retry.
    pub fn with_retry(mut self, outlook: Option<&RetryOutlook>) -> Self {
        if let Some(outlook) = outlook {
            self.retry_of_message_id = outlook.of_message_id;
            self.retry_block = outlook.block;
        }

        self
    }
}

/// What the database says about the retry of a `Run`: the `Message` of the one it retries, and what blocks a new retry.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RetryOutlook {
    pub of_message_id: Option<i64>,
    pub block: Option<RetryBlock>,
}

/// Why a `Run` can no longer retry. It holds only what does not pass with time: a paused `Agent`, an open `Run` or a used up
/// `Budget` are refusals of the click.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RetryBlock {
    /// Only in the panel: the conversation page knows whether its reader participates.
    NotParticipant,
    Archived,
    NotPresent,
    TaskLeft,
    TriggerDeleted,
}

/// The `Run` as its "Detalhes do `Run`" panel reads it. Only here does the `stderr` leave the database: `RunPayload` has
/// no field for it, so the stream and the `Message`s never carry it.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct RunDetails {
    pub id: i64,
    pub trigger: RunTriggerKind,
    pub agent_name: String,
    pub device_name: String,
    pub cli: AgentCli,
    pub model: Option<String>,
    pub status: RunStatus,
    pub cause: Option<RunCause>,
    pub error: Option<String>,
    pub stderr: Option<String>,
    pub exit_code: Option<i32>,
    pub tokens: RunTokens,
    pub triggered_at: Timestamp,
    pub started_at: Option<Timestamp>,
    pub finished_at: Option<Timestamp>,
    pub retry_block: Option<RetryBlock>,
    pub last_retry: Option<LastRetry>,
}

impl RunDetails {
    pub fn new(
        run: &Run,
        trigger: RunTriggerKind,
        retry_block: Option<RetryBlock>,
        last_retry: Option<LastRetry>,
    ) -> Self {
        Self {
            id: run.id,
            trigger,
            agent_name: run.agent_name.clone(),
            device_name: run.device_name.clone(),
            cli: run.cli,
            model: run.model.clone(),
            status: run.status,
            cause: run.cause,
            error: run.error.clone(),
            stderr: run.stderr.clone(),
            exit_code: run.exit_code,
            tokens: RunTokens {
                input: run.input_tokens,
                cache_write: run.cache_write_tokens,
                cache_read: run.cache_read_tokens,
                output: run.output_tokens,
            },
            triggered_at: run.triggered_at,
            started_at: run.started_at,
            finished_at: run.finished_at,
            retry_block,
            last_retry,
        }
    }
}

/// The newest `Run` that came from "Reexecutar" on a `Run`, for the places outside its conversation. A retry of a retry
/// counts. `href` is its `Message`.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct LastRetry {
    pub message_id: i64,
    pub status: RunStatus,
    pub finished_at: Option<Timestamp>,
    pub href: String,
}

/// What started a `Run`: a `Message` that a person or an `Agent` wrote, a `Task` notice that moved it, or a `Firing`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunTriggerKind {
    Message,
    Task,
    Firing,
}

#[factory(Run)]
pub struct RunFactory;

impl RunFactory {
    fn definition(fake: &mut Faker) -> impl IntoCreate<Run> {
        create!(Run {
            agent: Agent::factory(),
            channel: Channel::factory(),
            message: Message::factory(),
            status: RunStatus::Queued,
            agent_name: fake.word(),
            device_name: fake.word(),
            cli: AgentCli::Claude,
            triggered_at: laravel::now(),
        })
    }
}
