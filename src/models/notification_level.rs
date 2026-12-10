use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{Channel, Member};

/// Which new `Message`s of a conversation alert a `Member`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum NotificationLevel {
    All,
    Mentions,
    Nothing,
}

/// What a `Member` chose for one conversation. No row means the default of the conversation.
#[model]
pub struct NotificationChoice {
    pub id: i64,
    pub member_id: i64,
    pub channel_id: i64,
    /// What the `Member` chose; none means the default of the conversation.
    pub level: Option<NotificationLevel>,
    /// The `Member` silences the conversation until this instant, whatever the level. It never replaces the level.
    pub until: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub member: BelongsTo<Member>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}
