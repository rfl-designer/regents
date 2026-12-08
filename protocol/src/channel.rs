use crate::Version;
use crate::inventory::Inventory;
use crate::run::RunEvent;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::fmt;

/// Os valores dos `AgentSecret`s de um `Run`. O `Debug` mostra só os nomes.
#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct Secrets(pub BTreeMap<String, String>);

impl fmt::Debug for Secrets {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.debug_set().entries(self.0.keys()).finish()
    }
}

/// Só um nome com cara de credencial chega ao `Run`. O `Owner` ou `Admin` que o grava não é o dono do computador, e
/// quase toda outra variável muda o que o `Device` executa ou por onde passa o login da CLI.
pub fn is_secret_name(name: &str) -> bool {
    const SUFFIXES: [&str; 6] = ["_TOKEN", "_KEY", "_KEY_ID", "_SECRET", "PASSWORD", "_PAT"];
    const NAMES: [&str; 2] = ["DATABASE_URL", "REDIS_URL"];
    const CLI: [&str; 4] = ["ANTHROPIC_", "CLAUDE", "MCP_", "REGENTS_"];
    (NAMES.contains(&name) || SUFFIXES.iter().any(|suffix| name.ends_with(suffix)))
        && !CLI.iter().any(|prefix| name.starts_with(prefix))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    Macos,
    Linux,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeviceRef {
    pub id: i64,
    pub name: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiveRun {
    pub run_id: i64,
    pub last_sequence: i64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RejectReason {
    RootOutside,
    RootMissing,
    RootBusy,
    CliUnavailable,
    SessionLost,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Autonomy {
    /// O mais estrito: é o que vale quando falta o nível.
    #[default]
    Supervised,
    EditsAllowed,
    Autonomous,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Decision {
    ApproveOnce,
    ApproveRun,
    Reject,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingApproval {
    pub run_id: i64,
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: Version,
    pub daemon_version: String,
    pub platform: Platform,
    pub roots: Vec<String>,
    pub inventory: Inventory,
    pub runs: Vec<LiveRun>,
    #[serde(default)]
    pub approvals: Vec<PendingApproval>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum ServerMessage {
    #[serde(rename = "welcome")]
    Welcome { device: DeviceRef, runs: Vec<LiveRun> },
    #[serde(rename = "incompatible")]
    Incompatible { expected: Version },
    #[serde(rename = "run.start")]
    RunStart {
        run_id: i64,
        cli: String,
        model: Option<String>,
        root: String,
        native_session_id: Option<String>,
        input: String,
        autonomy: Autonomy,
        /// Os `DeviceMcpServer`s que o `Agent` liga, por nome.
        #[serde(default)]
        device_mcp: Vec<String>,
        #[serde(default)]
        env: Secrets,
    },
    /// A resposta de um `mcp.request`: o `result` do JSON-RPC.
    #[serde(rename = "mcp.response")]
    McpResponse {
        run_id: i64,
        request_id: u64,
        result: Value,
    },
    #[serde(rename = "run.stop")]
    RunStop { run_id: i64 },
    #[serde(rename = "inventory.refresh")]
    InventoryRefresh,
    #[serde(rename = "ack")]
    Ack { run_id: i64, sequence: i64 },
    #[serde(rename = "approval.decided")]
    ApprovalDecided {
        run_id: i64,
        key: String,
        decision: Decision,
        message: Option<String>,
    },
    #[serde(rename = "revoked")]
    Revoked,
    #[serde(rename = "ping")]
    Ping,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type")]
pub enum DaemonMessage {
    #[serde(rename = "hello")]
    Hello(Hello),
    #[serde(rename = "run.event")]
    Event {
        run_id: i64,
        sequence: i64,
        event: RunEvent,
    },
    /// Um `tools/list` ou `tools/call` que a ponte MCP de um `Run` repassa.
    #[serde(rename = "mcp.request")]
    McpRequest {
        run_id: i64,
        request_id: u64,
        method: String,
        params: Value,
    },
    #[serde(rename = "run.rejected")]
    RunRejected { run_id: i64, reason: RejectReason },
    #[serde(rename = "inventory")]
    Inventory { inventory: Inventory },
    #[serde(rename = "pong")]
    Pong,
    #[serde(other)]
    Unknown,
}
