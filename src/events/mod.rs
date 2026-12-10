use laravel::event::Event;
use laravel::time::Timestamp;

use crate::models::{
    AgentActivity, ApprovalPayload, ConversationKind, DeviceState, Kit, MessageChange, MessagePayload, RunPayload,
    ThreadSummary,
};

#[derive(Event)]
pub struct ExampleEvent {
    pub id: u64,
}

#[derive(Event)]
pub struct MessageCreated {
    pub workspace_id: i64,
    pub payload: MessagePayload,
    pub recipient_user_ids: Vec<i64>,
}

/// The author edited a `Message`, or it was deleted.
#[derive(Event)]
pub struct MessageUpdated {
    pub workspace_id: i64,
    pub payload: MessageChange,
    pub recipient_user_ids: Vec<i64>,
}

#[derive(Event)]
pub struct ReadMarkerUpdated {
    pub workspace_id: i64,
    pub user_id: i64,
    pub channel_id: i64,
    pub kind: ConversationKind,
    pub sequence: Option<i64>,
    pub message_id: Option<i64>,
    pub unread_count: i64,
}

#[derive(Event)]
pub struct ThreadUpdated {
    pub workspace_id: i64,
    pub payload: ThreadSummary,
    pub recipient_user_ids: Vec<i64>,
}

/// A `Task` or a `Column` of the `Board` of `channel_id` changed: the open page reads the `Board` again.
#[derive(Event)]
pub struct BoardUpdated {
    pub workspace_id: i64,
    pub channel_id: i64,
    pub recipient_user_ids: Vec<i64>,
}

#[derive(Event)]
pub struct SessionReset {
    pub workspace_id: i64,
    pub agent_id: i64,
    pub conversation_id: i64,
    pub member_name: String,
    pub at: Timestamp,
    pub recipient_user_ids: Vec<i64>,
}

#[derive(Event)]
pub struct MembershipChanged {
    pub workspace_id: i64,
    pub user_id: i64,
}

#[derive(Event)]
pub struct DeviceUpdated {
    pub device_id: i64,
    pub state: DeviceState,
    pub outdated: bool,
    pub recipients: Vec<(i64, Vec<i64>)>,
}

#[derive(Event)]
pub struct AgentUpdated {
    pub workspace_id: i64,
    pub agent_id: i64,
    pub name: String,
    pub kit: Kit,
    pub paused: bool,
    pub activity: AgentActivity,
    pub recipient_user_ids: Vec<i64>,
}

#[derive(Event)]
pub struct RunUpdated {
    pub workspace_id: i64,
    pub payload: RunPayload,
    pub recipient_user_ids: Vec<i64>,
}

/// Each group is the user ids that get one payload.
#[derive(Event)]
pub struct ApprovalUpdated {
    pub workspace_id: i64,
    pub groups: Vec<(Vec<i64>, ApprovalPayload)>,
}

/// A `WikiPage` was written or deleted: the summary, never the content.
#[derive(Event)]
pub struct WikiUpdated {
    pub workspace_id: i64,
    pub page_id: i64,
    pub channel_id: Option<i64>,
    pub title: String,
    pub summary: String,
    pub revision: i32,
    pub deleted: bool,
    pub recipient_user_ids: Vec<i64>,
}
