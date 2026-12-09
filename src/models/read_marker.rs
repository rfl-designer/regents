use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::{Channel, Member};

#[model]
pub struct ReadMarker {
    pub id: i64,
    pub member_id: i64,
    pub channel_id: i64,
    pub last_read_sequence: Option<i64>,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub member: BelongsTo<Member>,
    #[belongs_to]
    pub channel: BelongsTo<Channel>,
}

impl ReadMarker {
    /// Whether the `Member` read the `Message` at `sequence`. The `Message` of a `Run` exists, empty, before the `Run`
    /// writes it, so for one the marker counts only when it moved after `finished_at`.
    pub fn has_read(&self, sequence: i64, finished_at: Option<Timestamp>) -> bool {
        self.last_read_sequence >= Some(sequence) && finished_at.is_none_or(|end| self.updated_at >= end)
    }
}
