use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind")]
pub enum RunEvent {
    #[serde(rename = "started")]
    Started { native_session_id: String },
    /// A pasta de trabalho real do `Run`; `stale_base` vale quando o `TaskWorktree` nasceu de um `fetch` que falhou.
    #[serde(rename = "workdir")]
    Workdir {
        root: String,
        #[serde(default)]
        stale_base: bool,
    },
    #[serde(rename = "part.opened")]
    PartOpened { index: u32, part: Part },
    #[serde(rename = "part.delta")]
    PartDelta { index: u32, text: String },
    #[serde(rename = "part.closed")]
    PartClosed { index: u32, part: Part },
    #[serde(rename = "plan.updated")]
    PlanUpdated { index: u32, items: Vec<PlanItem> },
    #[serde(rename = "approval.requested")]
    ApprovalRequested(ApprovalAsk),
    /// O total do `Run` até agora, não o delta: reenviar é idempotente.
    #[serde(rename = "usage.updated")]
    UsageUpdated { tokens: Tokens },
    #[serde(rename = "finished")]
    Finished {
        result: FinishResult,
        exit_code: Option<i32>,
        error: Option<String>,
        tokens: Tokens,
        /// O fim do `stderr` da CLI, sem cores; os valores de `AgentSecret` saem como `***`. `None` sem `stderr`.
        #[serde(default)]
        stderr: Option<String>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ApprovalAsk {
    pub key: String,
    pub part: Option<u32>,
    pub action: ApprovalAction,
    pub reason: Option<String>,
    pub session_rules: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ApprovalAction {
    Command {
        command: String,
    },
    Edit {
        path: String,
        diff: Option<String>,
        input: Option<Value>,
    },
    Tool {
        name: String,
        input: Value,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum Part {
    Text {
        text: String,
    },
    Reasoning {
        text: String,
    },
    Tool {
        name: String,
        input: Value,
        state: ToolState,
        output: Option<String>,
    },
    Plan {
        items: Vec<PlanItem>,
    },
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolState {
    Running,
    Completed,
    Failed,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanItem {
    pub text: String,
    pub state: PlanState,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PlanState {
    Pending,
    InProgress,
    Completed,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FinishResult {
    Completed,
    Failed,
    Stopped,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Tokens {
    pub input: u64,
    pub cache_write: u64,
    pub cache_read: u64,
    pub output: u64,
}
