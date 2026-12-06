use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Agent, Channel};

/// What an `Agent` keeps of one `Channel` between `Run`s: the `claude` session to resume and the last `Message`
/// `sequence` the `Agent` has already read.
#[model]
pub struct AgentSession {
    pub id: i64,
    pub agent_id: i64,
    pub channel_id: i64,
    pub native_session_id: Option<String>,
    #[default]
    pub last_sequence: i64,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub agent: BelongsTo<Agent>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}
