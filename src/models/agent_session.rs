use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Agent, Channel};

/// What an `Agent` keeps of one conversation between `Run`s: the `claude` session to resume and the last `Message`
/// `sequence` the `Agent` has already read.
#[model]
pub struct AgentSession {
    pub id: i64,
    pub agent_id: i64,
    pub channel_id: i64,
    pub native_session_id: Option<String>,
    #[default]
    pub last_sequence: i64,
    /// The next `Run` starts a new native session with the transcript of the conversation.
    #[default]
    pub reseed: bool,
    /// Grows with each reset and each reseed. A `started` writes the `Session` only when its `Run` saw the current one.
    #[default]
    pub version: i32,
    /// A `Run` of this `Session` already received `started`.
    #[default]
    pub has_started: bool,
    /// The `AgentMemory` revision the native session already holds.
    pub memory_revision: Option<i32>,
    /// The revision of the last `AgentInstructions` the native session received; 0 when it holds none.
    #[default]
    pub instructions_revision: i32,
    /// The CLI opened another session in place of the resumed one: the next `Run` treats it as new.
    #[default]
    pub resume_lost: bool,
    /// The working folder where the native session began; `None` before this field: the root of the `Agent`.
    pub native_root: Option<String>,
    /// The origin `Member` of the `Session` of the `Maestro`; 0 for "no origin", the only value of other `Agent`s.
    #[default]
    pub origin_member_id: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}
