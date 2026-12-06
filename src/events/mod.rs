use laravel::event::Event;

use crate::models::{AgentActivity, DeviceState, Kit, MessagePayload, RunPayload};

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

#[derive(Event)]
pub struct ReadMarkerUpdated {
    pub workspace_id: i64,
    pub user_id: i64,
    pub channel_id: i64,
    pub sequence: Option<i64>,
    pub message_id: Option<i64>,
    pub unread_count: i64,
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
