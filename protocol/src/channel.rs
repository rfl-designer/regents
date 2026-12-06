use crate::Version;
use crate::inventory::Inventory;
use crate::run::RunEvent;
use serde::{Deserialize, Serialize};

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
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Hello {
    pub protocol: Version,
    pub daemon_version: String,
    pub platform: Platform,
    pub roots: Vec<String>,
    pub inventory: Inventory,
    pub runs: Vec<LiveRun>,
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
    },
    #[serde(rename = "run.stop")]
    RunStop { run_id: i64 },
    #[serde(rename = "inventory.refresh")]
    InventoryRefresh,
    #[serde(rename = "ack")]
    Ack { run_id: i64, sequence: i64 },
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
    #[serde(rename = "run.rejected")]
    RunRejected { run_id: i64, reason: RejectReason },
    #[serde(rename = "inventory")]
    Inventory { inventory: Inventory },
    #[serde(rename = "pong")]
    Pong,
    #[serde(other)]
    Unknown,
}
