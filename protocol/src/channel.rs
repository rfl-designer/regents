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
    WorktreeFailed,
    #[serde(other)]
    Unknown,
}

/// Por que o daemon deixou um `TaskWorktree` no disco ao atender um `worktree.remove`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum KeptReason {
    Dirty,
    Unpushed,
    Busy,
    /// Um comando git da checagem falhou: na dúvida, o daemon não apaga.
    Unchecked,
    /// O worktree tem um submódulo ou um repositório dentro de uma pasta ignorada: o daemon não o apaga.
    Nested,
    #[serde(other)]
    Unknown,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct KeptWorktree {
    /// O nome da pasta do topo do repositório.
    pub repository: String,
    pub reason: KeptReason,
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

/// Um `Attachment` que o `Run` pode ler: o daemon o pede por `id` e o servidor o entrega em `attachment.chunk`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AttachmentRef {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub content_type: String,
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
        /// Só num `Run` de `Task`, para um daemon 2.6 ou mais.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        task_id: Option<i64>,
        /// A pasta de trabalho em que a sessão nativa começou; só com `native_session_id`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        session_root: Option<String>,
        input: String,
        autonomy: Autonomy,
        /// Os `DeviceMcpServer`s que o `Agent` liga, por nome.
        #[serde(default)]
        device_mcp: Vec<String>,
        #[serde(default)]
        env: Secrets,
        /// Os `Attachment`s do gatilho, do delta e do reseed.
        #[serde(default)]
        attachments: Vec<AttachmentRef>,
    },
    /// Um pedaço de um `Attachment`: `data` é base64 de até 256 KiB de bytes, em quadro de texto. Os pedaços de um
    /// `attachment_id` chegam em ordem de `index` e o último traz `last`.
    #[serde(rename = "attachment.chunk")]
    AttachmentChunk {
        run_id: i64,
        attachment_id: i64,
        index: u32,
        last: bool,
        data: String,
    },
    /// O servidor não entrega o `Attachment` pedido: fora do escopo do `Agent`, sem arquivo ou `Run` que não vive.
    #[serde(rename = "attachment.failed")]
    AttachmentFailed { run_id: i64, attachment_id: i64 },
    /// O servidor guardou o arquivo de um `attachment.upload` como `Attachment` solto do `Agent`: o `post_message`
    /// o liga à `Message` pelo id.
    #[serde(rename = "attachment.stored")]
    AttachmentStored {
        run_id: i64,
        upload_id: u64,
        attachment_id: i64,
    },
    /// O servidor recusou o envio: `Run` que não vive, arquivo grande demais ou pedaço fora de ordem.
    #[serde(rename = "attachment.upload_failed")]
    UploadFailed {
        run_id: i64,
        upload_id: u64,
        reason: String,
    },
    /// A resposta de um `mcp.request`: o `result` do JSON-RPC.
    #[serde(rename = "mcp.response")]
    McpResponse {
        run_id: i64,
        request_id: u64,
        result: Value,
    },
    /// Pede que o daemon remova os `TaskWorktrees` limpos da `Task`; ele responde `worktree.removal`.
    #[serde(rename = "worktree.remove")]
    WorktreeRemove { task_id: i64, generation: i32 },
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
    /// O daemon pede os bytes de um `Attachment` do `Run`.
    #[serde(rename = "attachment.request")]
    AttachmentRequest { run_id: i64, attachment_id: i64 },
    /// Um pedaço de um arquivo que o `Agent` quer publicar com `post_message(attachments)`: `data` é base64 de até
    /// 256 KiB, em ordem de `index`, e o último traz `last`. O servidor responde `attachment.stored` ou
    /// `attachment.upload_failed`.
    #[serde(rename = "attachment.upload")]
    AttachmentUpload {
        run_id: i64,
        upload_id: u64,
        name: String,
        index: u32,
        last: bool,
        data: String,
    },
    #[serde(rename = "run.rejected")]
    RunRejected {
        run_id: i64,
        reason: RejectReason,
        /// A primeira linha do erro do git, no `worktree_failed`.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        detail: Option<String>,
    },
    /// Os `TaskWorktrees` que ficaram; lista vazia: tudo saiu, ou não havia nenhum.
    #[serde(rename = "worktree.removal")]
    WorktreeRemoval {
        task_id: i64,
        generation: i32,
        kept: Vec<KeptWorktree>,
    },
    #[serde(rename = "inventory")]
    Inventory { inventory: Inventory },
    #[serde(rename = "pong")]
    Pong,
    #[serde(other)]
    Unknown,
}
