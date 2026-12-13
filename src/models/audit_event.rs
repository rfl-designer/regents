use laravel::db::Json;
use laravel::model::model;
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A change to the configuration of a `Workspace`, written in the transaction of the change. The row is append-only:
/// the database refuses `UPDATE` and `DELETE`. Names are copies, so the row still reads after the subject is renamed or
/// deleted. `workspace_id` is empty for a `Device` that no `Workspace` has a grant of yet.
#[model]
pub struct AuditEvent {
    pub id: i64,
    pub workspace_id: Option<i64>,
    /// `None` when the host CLI made the change.
    pub user_id: Option<i64>,
    pub user_name: String,
    pub subject_type: AuditSubject,
    pub subject_id: i64,
    pub subject_name: String,
    pub action: AuditAction,
    pub before: Option<Json<Value>>,
    pub after: Option<Json<Value>>,
    /// The `Agent`s the change came through: the `Maestro`, and in a chain the `Agent` that mentioned it. `None` for a
    /// change of the screen.
    #[default]
    pub via: Option<Json<Vec<String>>>,
    pub created_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AuditSubject {
    Agent,
    AgentBudget,
    AgentSecret,
    ChannelRoot,
    Device,
    DeviceGrant,
    DeviceGrantBudget,
    Invitation,
    McpServer,
    Member,
    Message,
    Routine,
}

impl AuditSubject {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Agent => "agent",
            Self::AgentBudget => "agent_budget",
            Self::AgentSecret => "agent_secret",
            Self::ChannelRoot => "channel_root",
            Self::Device => "device",
            Self::DeviceGrant => "device_grant",
            Self::DeviceGrantBudget => "device_grant_budget",
            Self::Invitation => "invitation",
            Self::McpServer => "mcp_server",
            Self::Member => "member",
            Self::Message => "message",
            Self::Routine => "routine",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum AuditAction {
    Created,
    Updated,
    Removed,
    Revoked,
    Paired,
    Paused,
    Resumed,
    Archived,
    RiskChanged,
    CredentialChanged,
    ValueChanged,
}
