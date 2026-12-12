use crate::adapter::{self, Adapter, Launch, Step};
use crate::attachments::{self, Delivery, RunDir};
use crate::config::{self, Paths};
use crate::environment::login_env;
use crate::redact::Redaction;
use crate::worktree::{self, Repository, Worktrees};
use crate::{mcp, power};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use regents_protocol::channel::{
    AttachmentRef, Autonomy, DaemonMessage, Decision, LiveRun, PendingApproval, RejectReason, Secrets, is_secret_name,
};
use regents_protocol::inventory::CLIS;
use regents_protocol::run::RunEvent;
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::io::Write;
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::process::{Child, ChildStderr, ChildStdin};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::sync::oneshot;
use tokio::task::JoinHandle;
use tokio::time::Instant;

const DELTA_WINDOW: Duration = Duration::from_millis(100);
const STDERR_GRACE: Duration = Duration::from_secs(2);
const STDERR_KEPT: usize = 8192;
const STOP_GRACE: Duration = Duration::from_secs(10);
const STOPPED: &str = "the Run was stopped";
/// O tempo sem receber pedaço de um `Attachment` antes de desistir dele.
const DOWNLOAD_IDLE: Duration = Duration::from_secs(60);

/// O que o servidor responde a um `attachment.request`.
enum Piece {
    Chunk { index: u32, last: bool, data: String },
    Failed,
}

pub struct StartRun {
    pub run_id: i64,
    pub cli: String,
    pub model: Option<String>,
    pub root: String,
    pub native_session_id: Option<String>,
    pub input: String,
    pub autonomy: Autonomy,
    pub device_mcp: Vec<String>,
    pub env: Secrets,
    pub attachments: Vec<AttachmentRef>,
    pub task_id: Option<i64>,
    pub session_root: Option<String>,
}

struct Process {
    root: PathBuf,
    since: u64,
    pid: Option<u32>,
    stop: Arc<Notify>,
    decisions: UnboundedSender<Verdict>,
    /// A pasta dos anexos, que o `shutdown` apaga porque ele sai sem rodar os destrutores.
    folder: Option<PathBuf>,
}

type Verdict = (String, Decision, Option<String>);

/// Eventos de um `Run` que o servidor ainda não confirmou com `ack`.
#[derive(Default)]
struct Journal {
    last: i64,
    unacked: VecDeque<(i64, RunEvent)>,
    ended: bool,
}

#[derive(Default)]
struct Live {
    runs: HashMap<i64, Process>,
    journals: HashMap<i64, Journal>,
    open: HashMap<i64, Vec<String>>,
    awake: Option<Child>,
    connected: bool,
    since: u64,
    /// As chamadas MCP que esperam o servidor, por `request_id`.
    calls: HashMap<u64, (i64, oneshot::Sender<Value>)>,
    next_call: u64,
    /// Os `Attachment`s que esperam pedaços, por `Run` e id.
    downloads: HashMap<(i64, i64), UnboundedSender<Piece>>,
    /// Os envios que esperam o `attachment.stored`, por `Run` e id do envio: o id do `Attachment` ou o motivo.
    uploads: HashMap<(i64, u64), oneshot::Sender<Result<i64, String>>>,
    next_upload: u64,
}

/// O MCP `regents` de um `Run`: o socket e o `--mcp-config`, apagados quando o `Run` acaba.
struct Gateway {
    server: JoinHandle<()>,
    socket: PathBuf,
    config: PathBuf,
    servers: serde_json::Map<String, Value>,
}

impl Drop for Gateway {
    fn drop(&mut self) {
        self.server.abort();
        let _ = std::fs::remove_file(&self.socket);
        let _ = std::fs::remove_file(&self.config);
    }
}

#[derive(Clone)]
pub struct Runner {
    paths: Arc<Paths>,
    worktrees: Worktrees,
    out: UnboundedSender<DaemonMessage>,
    live: Arc<Mutex<Live>>,
}

struct Emitter {
    run_id: i64,
    runner: Runner,
    redaction: Redaction,
    /// O fim de um `part.delta` que pode começar um valor de `AgentSecret`: sai com o próximo pedaço do mesmo `part`.
    held: BTreeMap<u32, String>,
}

/// Por que `admit` recusa o `Run`; só o `worktree_failed` leva um `detail`.
struct Refusal(RejectReason, Option<String>);

impl From<RejectReason> for Refusal {
    fn from(reason: RejectReason) -> Self {
        Self(reason, None)
    }
}

/// O `TaskWorktree` que o `Run` pede: `execute` o cria antes de iniciar a CLI.
struct Requested {
    task_id: i64,
    repo: Repository,
    path: PathBuf,
}

struct Admitted {
    workdir: PathBuf,
    worktree: Option<Requested>,
    decisions: UnboundedReceiver<Verdict>,
}

enum Conversation {
    MissingConversation,
    Finished(Vec<RunEvent>),
}

impl Runner {
    pub fn new(paths: Paths) -> (Self, UnboundedReceiver<DaemonMessage>) {
        let (out, outgoing) = unbounded_channel();
        let runner = Self {
            worktrees: Worktrees::load(&paths),
            paths: Arc::new(paths),
            out,
            live: Arc::default(),
        };
        (runner, outgoing)
    }

    pub fn start(&self, start: StartRun) {
        if self.live().runs.contains_key(&start.run_id) {
            tracing::warn!("o run {} já está em execução; ignoro o `run.start`", start.run_id);
            return;
        }
        match self.admit(&start) {
            Ok(admitted) => {
                tokio::spawn(self.clone().execute(start, admitted));
            }
            Err(Refusal(reason, detail)) => self.reject(start.run_id, reason, detail),
        }
    }

    pub fn remove_worktrees(&self, task_id: i64, generation: i32) {
        let runner = self.clone();
        tokio::spawn(async move {
            let in_use = |path: &Path| runner.live().runs.values().any(|run| run.root.starts_with(path));
            let kept = runner.worktrees.remove(task_id, in_use).await;
            let _ = runner.out.send(DaemonMessage::WorktreeRemoval {
                task_id,
                generation,
                kept,
            });
        });
    }

    fn admit(&self, start: &StartRun) -> Result<Admitted, Refusal> {
        if start.task_id.is_some_and(|task_id| task_id < 1) {
            return Err(Refusal(
                RejectReason::WorktreeFailed,
                Some("task_id inválido".to_owned()),
            ));
        }
        let config = self.paths.load().map_err(|error| {
            tracing::warn!("não li o config.json: {error}");
            RejectReason::RootOutside
        })?;
        let root = std::fs::canonicalize(&start.root)
            .ok()
            .filter(|path| path.is_dir())
            .ok_or(RejectReason::RootMissing)?;
        let allowed = config
            .roots
            .iter()
            .filter_map(|allowed| std::fs::canonicalize(allowed).ok())
            .any(|allowed| root.starts_with(allowed));
        if !allowed || root.starts_with(self.worktrees.folder()) {
            return Err(RejectReason::RootOutside.into());
        }
        if !CLIS.contains(&start.cli.as_str()) {
            return Err(RejectReason::CliUnavailable.into());
        }
        let worktree = match start.task_id {
            Some(task_id) => worktree::repository_of(&root)
                .map_err(|detail| {
                    let detail = redaction_of(&secrets_of(start)).text(&detail);
                    Refusal(RejectReason::WorktreeFailed, Some(worktree::clip(&detail)))
                })?
                .map(|repo| {
                    let path = self.worktrees.place(task_id, &repo);
                    Requested { task_id, repo, path }
                }),
            None => None,
        };
        let workdir = match &worktree {
            Some(worktree) => match root.strip_prefix(&worktree.repo.top) {
                Ok(inside) if !inside.as_os_str().is_empty() => worktree.path.join(inside),
                _ => worktree.path.clone(),
            },
            None => root,
        };
        let mut live = self.live();
        let overlaps = live
            .runs
            .values()
            .any(|run| run.root.starts_with(&workdir) || workdir.starts_with(&run.root));
        if overlaps {
            return Err(RejectReason::RootBusy.into());
        }
        // A pasta de um worktree removido ainda não existe aqui: o caminho igual ao da chave é a mesma pasta, e a
        // sessão da CLI, que vive pelo caminho, volta com ela.
        let moved = start
            .session_root
            .as_ref()
            .is_some_and(|session| std::fs::canonicalize(session).unwrap_or_else(|_| session.into()) != workdir);
        if moved {
            return Err(RejectReason::SessionLost.into());
        }
        let (decisions, verdicts) = unbounded_channel();
        live.runs.insert(
            start.run_id,
            Process {
                root: workdir.clone(),
                since: unix_now(),
                pid: None,
                stop: Arc::default(),
                decisions,
                folder: None,
            },
        );
        live.journals.insert(start.run_id, Journal::default());
        if live.awake.is_none() {
            live.awake = power::hold();
        }
        self.persist(&live);
        Ok(Admitted {
            workdir,
            worktree,
            decisions: verdicts,
        })
    }

    async fn execute(self, start: StartRun, admitted: Admitted) {
        let Admitted {
            workdir,
            worktree,
            mut decisions,
        } = admitted;
        let mut env = login_env().await;
        let secrets = secrets_of(&start);
        let redaction = redaction_of(&secrets);
        env.extend(secrets);
        let mut stale_base = false;
        if let Some(Requested { task_id, repo, path }) = worktree {
            match self.worktrees.ensure(task_id, &repo, &path).await {
                Ok(stale) => stale_base = stale,
                Err(detail) => {
                    return self.abort(
                        start.run_id,
                        RejectReason::WorktreeFailed,
                        Some(worktree::clip(&redaction.text(&detail))),
                    );
                }
            }
        }
        if start.task_id.is_some() && !workdir.exists() {
            let task_id = start.task_id.unwrap_or_default();
            let detail = format!(
                "a pasta da raiz não existe na branch `regents/task-{task_id}` da Task: traga a pasta para essa branch ou mude a raiz do Agent"
            );
            return self.abort(
                start.run_id,
                RejectReason::WorktreeFailed,
                Some(worktree::clip(&redaction.text(&detail))),
            );
        }
        let gateway = match self.open_gateway(&start, redaction.clone()) {
            Ok(gateway) => gateway,
            Err(error) => {
                tracing::warn!("não abri o MCP `regents` do run {}: {error}", start.run_id);
                return self.abort(start.run_id, RejectReason::CliUnavailable, None);
            }
        };
        let mut emitter = Emitter {
            run_id: start.run_id,
            runner: self.clone(),
            redaction,
            held: BTreeMap::new(),
        };
        emitter.send(RunEvent::Workdir {
            root: workdir.to_string_lossy().into_owned(),
            stale_base,
        });
        let stop = self.live().runs.get(&start.run_id).map(|process| process.stop.clone());
        let stop = stop.unwrap_or_default();
        let folder = self.open_folder(start.run_id);
        let files = match &folder {
            Some(folder) => self.download_all(start.run_id, &start.attachments, folder.path()).await,
            None => Vec::new(),
        };
        let input = format!("{}{}", start.input, attachments::section(&files));
        let delivery = folder.as_ref().map(|folder| Delivery {
            dir: folder.path().to_owned(),
            images: attachments::images(&files),
        });
        let launch = Launch {
            cli: &start.cli,
            model: start.model.as_deref().filter(|model| !model.is_empty()),
            resume: start.native_session_id.as_deref(),
            autonomy: start.autonomy,
            root: &workdir,
            input: &input,
            env: &env,
            mcp_config: &gateway.config,
            mcp_servers: &gateway.servers,
            home: self.paths.home(),
            delivery: delivery.as_ref(),
        };
        let spawned = adapter::launch(&launch).and_then(|(mut command, adapter)| {
            let child = command.spawn()?;
            self.track(start.run_id, child.id());
            Ok((child, adapter))
        });
        let (child, adapter) = match spawned {
            Ok(spawned) => spawned,
            Err(error) => {
                tracing::warn!("não iniciei o `{}`: {error}", start.cli);
                return self.abort(start.run_id, RejectReason::CliUnavailable, None);
            }
        };
        let last_events = match converse(child, adapter, &mut emitter, &stop, &mut decisions).await {
            Conversation::Finished(events) => events,
            Conversation::MissingConversation => {
                tracing::info!("o `{}` não achou a sessão; recuso o run com `session_lost`", start.cli);
                return self.abort(start.run_id, RejectReason::SessionLost, None);
            }
        };
        self.release(start.run_id);
        // A pasta some antes do último evento: quem vê o fim do `Run` já não a acha.
        drop(folder);
        last_events.into_iter().for_each(|event| emitter.send(event));
    }

    /// A pasta própria do `Run`, fora da raiz. Sem ela os anexos não chegam, e o `Run` anda sem eles.
    fn open_folder(&self, run_id: i64) -> Option<RunDir> {
        match RunDir::create(run_id) {
            Ok(folder) => {
                if let Some(process) = self.live().runs.get_mut(&run_id) {
                    process.folder = Some(folder.path().to_owned());
                }
                Some(folder)
            }
            Err(error) => {
                tracing::warn!("não criei a pasta dos anexos do run {run_id}: {error}");
                None
            }
        }
    }

    /// Baixa um `Attachment` por vez para `folder`. O que não vem fica sem caminho, e o prompt diz isso.
    async fn download_all(
        &self,
        run_id: i64,
        files: &[AttachmentRef],
        folder: &Path,
    ) -> Vec<(AttachmentRef, Option<PathBuf>)> {
        let mut delivered = Vec::new();
        for file in files {
            let path = folder.join(attachments::file_name(file));
            let saved = match self.download(run_id, file, &path).await {
                Ok(()) => Some(path),
                Err(reason) => {
                    tracing::warn!("não baixei o anexo {} do run {run_id}: {reason}", file.id);
                    None
                }
            };
            delivered.push((file.clone(), saved));
        }
        delivered
    }

    async fn download(&self, run_id: i64, file: &AttachmentRef, path: &Path) -> Result<(), String> {
        let (pieces, mut received) = unbounded_channel();
        self.live().downloads.insert((run_id, file.id), pieces);
        let _ = self.out.send(DaemonMessage::AttachmentRequest {
            run_id,
            attachment_id: file.id,
        });
        let bytes = Self::collect(&mut received, file).await;
        self.live().downloads.remove(&(run_id, file.id));
        let bytes = bytes?;
        let mut open = std::fs::OpenOptions::new();
        open.write(true).create_new(true).mode(0o600);
        open.open(path)
            .and_then(|mut target| target.write_all(&bytes))
            .map_err(|error| error.to_string())
    }

    /// Os pedaços em ordem. Um `index` 0 recomeça o arquivo: a conexão caiu e o servidor mandou de novo.
    async fn collect(received: &mut UnboundedReceiver<Piece>, file: &AttachmentRef) -> Result<Vec<u8>, String> {
        // A folga cobre um tamanho que o servidor errou por pouco.
        let limit = usize::try_from(file.size).unwrap_or(0).saturating_add(1024 * 1024);
        let (mut bytes, mut next) = (Vec::new(), 0);
        loop {
            let piece = tokio::time::timeout(DOWNLOAD_IDLE, received.recv())
                .await
                .map_err(|_| "o servidor parou de mandar pedaços".to_owned())?
                .ok_or_else(|| "o pedido foi cancelado".to_owned())?;
            let Piece::Chunk { index, last, data } = piece else {
                return Err("o servidor não entrega este anexo".to_owned());
            };
            if index == 0 {
                bytes.clear();
                next = 0;
            }
            if index != next {
                return Err(format!("o pedaço {index} veio no lugar do {next}"));
            }
            next += 1;
            bytes.extend(STANDARD.decode(data).map_err(|error| error.to_string())?);
            if bytes.len() > limit {
                return Err("o arquivo passou do tamanho dito".to_owned());
            }
            if last {
                return Ok(bytes);
            }
        }
    }

    pub fn attachment_chunk(&self, run_id: i64, attachment_id: i64, index: u32, last: bool, data: String) {
        if let Some(pieces) = self.live().downloads.get(&(run_id, attachment_id)) {
            let _ = pieces.send(Piece::Chunk { index, last, data });
        }
    }

    pub fn attachment_failed(&self, run_id: i64, attachment_id: i64) {
        if let Some(pieces) = self.live().downloads.get(&(run_id, attachment_id)) {
            let _ = pieces.send(Piece::Failed);
        }
    }

    fn open_gateway(&self, start: &StartRun, redaction: Redaction) -> config::Result<Gateway> {
        let run_id = start.run_id;
        self.paths.ensure_home()?;
        let socket = self.paths.socket(run_id);
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket)?;

        let mut servers = serde_json::Map::new();
        let local = self.paths.load()?.mcp_servers;
        for name in &start.device_mcp {
            match local.get(name) {
                Some(server) => {
                    servers.insert(name.clone(), serde_json::to_value(server)?);
                }
                None => tracing::warn!("o `Agent` pede o servidor MCP `{name}`, que este `Device` não declara"),
            }
        }
        servers.insert(
            "regents".to_owned(),
            json!({
                "command": std::env::current_exe()?,
                "args": ["mcp", "--run", run_id.to_string()],
                "env": { "REGENTS_DEVICE_HOME": self.paths.home() },
            }),
        );
        let config = self.paths.mcp_config(run_id);
        let _ = std::fs::remove_file(&config);
        std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(&config)?
            .write_all(json!({ "mcpServers": servers }).to_string().as_bytes())?;

        let runner = self.clone();
        let server = mcp::serve(listener, move |method, params| {
            let runner = runner.clone();
            let params = redaction.value(params);
            async move { runner.forward(run_id, method, params).await }
        });
        Ok(Gateway {
            server,
            socket,
            config,
            servers,
        })
    }

    /// As ferramentas que só o daemon cumpre, porque só ele tem a raiz e a pasta do `Run`, vão antes ao servidor.
    async fn forward(&self, run_id: i64, method: String, params: Value) -> Value {
        if method == "tools/call" {
            match params["name"].as_str() {
                Some("fetch_attachment") => return self.fetch_attachment(run_id, method, params).await,
                Some("post_message") => return self.post_message(run_id, method, params).await,
                _ => {}
            }
        }

        self.relay(run_id, method, params).await
    }

    /// O servidor confere o escopo do `Agent` e diz qual arquivo é; o daemon o baixa para a pasta do `Run`.
    async fn fetch_attachment(&self, run_id: i64, method: String, params: Value) -> Value {
        let mut result = self.relay(run_id, method, params).await;
        let Some(file) = result
            .get_mut("attachment")
            .map(Value::take)
            .and_then(|file| serde_json::from_value::<AttachmentRef>(file).ok())
            .filter(|_| result["isError"] != true)
        else {
            return result;
        };
        let Some(folder) = self.live().runs.get(&run_id).and_then(|process| process.folder.clone()) else {
            return tool_error("This Run has no folder for files.");
        };
        let path = folder.join(attachments::file_name(&file));
        // Um anexo que já veio no início do `Run` está na pasta.
        if !path.exists()
            && let Err(reason) = self.download(run_id, &file, &path).await
        {
            tracing::warn!("não baixei o anexo {} do run {run_id}: {reason}", file.id);
            return tool_error("The file could not be downloaded.");
        }

        json!({ "content": [{ "type": "text", "text": format!(
            "Saved {} ({} bytes, {}) at {}. Read it with your file tools.",
            file.name, file.size, file.content_type, path.display()
        ) }] })
    }

    /// Um `post_message` com `attachments` só sai se cada caminho, já resolvido, fica na raiz do `Run` ou na pasta
    /// dele. Os arquivos sobem antes, e o servidor liga os ids à `Message`; um caminho negado não publica nada.
    async fn post_message(&self, run_id: i64, method: String, mut params: Value) -> Value {
        let paths = match params["arguments"]["attachments"].as_array() {
            None => Vec::new(),
            Some(paths) => match paths
                .iter()
                .map(|path| path.as_str().map(PathBuf::from))
                .collect::<Option<Vec<_>>>()
            {
                Some(paths) => paths,
                None => return tool_error("Nothing was posted. `attachments` is a list of paths."),
            },
        };
        if let Some(arguments) = params["arguments"].as_object_mut() {
            arguments.remove("attachments");
            // Os ids são do envio do daemon: o que o `Agent` escrever aqui não vale.
            arguments.remove("attachment_ids");
        }
        if !paths.is_empty() {
            let (root, folder) = {
                let live = self.live();
                match live.runs.get(&run_id) {
                    Some(process) => (process.root.clone(), process.folder.clone()),
                    None => return tool_error("This Run can no longer post files."),
                }
            };
            let files = match attachments::outgoing(&paths, &root, folder.as_deref()) {
                Ok(files) => files,
                Err(refusal) => return tool_error(&format!("Nothing was posted. {refusal}")),
            };
            let mut ids = Vec::new();
            for file in files {
                match self.upload(run_id, &file).await {
                    Ok(id) => ids.push(id),
                    Err(reason) => return tool_error(&format!("Nothing was posted. {reason}")),
                }
            }
            params["arguments"]["attachment_ids"] = json!(ids);
        }

        self.relay(run_id, method, params).await
    }

    /// Manda o arquivo em pedaços de 256 KiB e espera o servidor guardá-lo.
    async fn upload(&self, run_id: i64, file: &attachments::Outgoing) -> Result<i64, String> {
        let bytes = tokio::fs::read(&file.path)
            .await
            .map_err(|error| format!("{} could not be read: {error}", file.name))?;
        let (stored, answer) = oneshot::channel();
        let upload_id = {
            let mut live = self.live();
            if !live.connected {
                return Err("The connection to Regents was lost.".to_owned());
            }
            live.next_upload += 1;
            let upload_id = live.next_upload;
            live.uploads.insert((run_id, upload_id), stored);
            upload_id
        };
        let pieces: Vec<&[u8]> = match bytes.is_empty() {
            true => vec![&[]],
            false => bytes.chunks(attachments::UPLOAD_CHUNK).collect(),
        };
        let count = pieces.len();
        for (index, piece) in pieces.into_iter().enumerate() {
            let _ = self.out.send(DaemonMessage::AttachmentUpload {
                run_id,
                upload_id,
                name: file.name.clone(),
                index: u32::try_from(index).unwrap_or(u32::MAX),
                last: index + 1 == count,
                data: STANDARD.encode(piece),
            });
            tokio::task::yield_now().await;
        }
        let answer = answer.await;
        self.live().uploads.remove(&(run_id, upload_id));

        match answer {
            Ok(Ok(id)) => Ok(id),
            Ok(Err(reason)) => Err(format!("{} was refused: {reason}", file.name)),
            Err(_) => Err("The connection to Regents was lost.".to_owned()),
        }
    }

    pub fn attachment_stored(&self, run_id: i64, upload_id: u64, attachment_id: i64) {
        if let Some(answer) = self.live().uploads.remove(&(run_id, upload_id)) {
            let _ = answer.send(Ok(attachment_id));
        }
    }

    pub fn upload_failed(&self, run_id: i64, upload_id: u64, reason: String) {
        if let Some(answer) = self.live().uploads.remove(&(run_id, upload_id)) {
            let _ = answer.send(Err(reason));
        }
    }

    async fn relay(&self, run_id: i64, method: String, params: Value) -> Value {
        let (answer, answered) = oneshot::channel();
        let list = method == "tools/list";
        {
            let mut live = self.live();
            if live.connected {
                live.next_call += 1;
                let request_id = live.next_call;
                live.calls.insert(request_id, (run_id, answer));
                let _ = self.out.send(DaemonMessage::McpRequest {
                    run_id,
                    request_id,
                    method,
                    params,
                });
            }
        }
        answered.await.unwrap_or_else(|_| match list {
            true => json!({ "tools": [] }),
            false => json!({
                "isError": true,
                "content": [{ "type": "text", "text": "The connection to Regents was lost. The action may or may not have run: check before you retry." }],
            }),
        })
    }

    pub fn mcp_response(&self, run_id: i64, request_id: u64, result: Value) {
        let mut live = self.live();
        if live.calls.get(&request_id).is_some_and(|(owner, _)| *owner == run_id)
            && let Some((_, answer)) = live.calls.remove(&request_id)
        {
            let _ = answer.send(result);
        }
    }

    fn release(&self, run_id: i64) {
        let mut live = self.live();
        live.runs.remove(&run_id);
        live.open.remove(&run_id);
        live.calls.retain(|_, (owner, _)| *owner != run_id);
        live.downloads.retain(|(owner, _), _| *owner != run_id);
        live.uploads.retain(|(owner, _), _| *owner != run_id);
        if live.runs.is_empty() {
            live.awake = None;
        }
        self.persist(&live);
    }

    fn track(&self, run_id: i64, pid: Option<u32>) {
        if let Some(process) = self.live().runs.get_mut(&run_id) {
            process.pid = pid;
        }
    }

    pub fn stop(&self, run_id: i64) {
        match self.live().runs.get(&run_id) {
            Some(process) => process.stop.notify_one(),
            None => tracing::info!("o run {run_id} não está neste daemon; ignoro o `run.stop`"),
        }
    }

    pub fn decide(&self, run_id: i64, key: String, decision: Decision, message: Option<String>) {
        match self.live().runs.get(&run_id) {
            Some(process) => {
                let _ = process.decisions.send((key, decision, message));
            }
            None => tracing::info!("o run {run_id} não está neste daemon; ignoro o `approval.decided`"),
        }
    }

    /// Os pedidos de permissão que o `claude` ainda espera, dos `Run`s vivos.
    pub fn pending_approvals(&self) -> Vec<PendingApproval> {
        let live = self.live();
        let mut approvals: Vec<PendingApproval> = live
            .open
            .iter()
            .flat_map(|(&run_id, keys)| {
                keys.iter().map(move |key| PendingApproval {
                    run_id,
                    key: key.clone(),
                })
            })
            .collect();
        approvals.sort_by_key(|approval| approval.run_id);
        approvals
    }

    /// Mata os processos vivos sem esperar e deixa o estado como o de um daemon parado.
    pub fn shutdown(&self) {
        let mut live = self.live();
        live.runs.drain().for_each(|(_, process)| {
            kill_group(process.pid);
            if let Some(folder) = process.folder {
                let _ = std::fs::remove_dir_all(folder);
            }
        });
        live.awake = None;
        live.connected = false;
        self.persist(&live);
    }

    pub fn set_connected(&self, connected: bool) {
        let mut live = self.live();
        live.connected = connected;
        if !connected {
            // A resposta se perdeu com o canal: a chamada volta com erro, e o servidor não executa depois.
            live.calls.clear();
            live.uploads.clear();
        }
        live.since = unix_now();
        self.persist(&live);
    }

    pub fn ack(&self, run_id: i64, sequence: i64) {
        let mut live = self.live();
        if let Some(journal) = live.journals.get_mut(&run_id) {
            journal.confirm(sequence);
            if journal.is_done() {
                live.journals.remove(&run_id);
            }
        }
    }

    /// Os `Run`s com eventos que o servidor ainda não confirmou, com o maior número enviado.
    pub fn hello_runs(&self) -> Vec<LiveRun> {
        let live = self.live();
        let mut runs: Vec<LiveRun> = live
            .journals
            .iter()
            .map(|(&run_id, journal)| LiveRun {
                run_id,
                last_sequence: journal.last,
            })
            .collect();
        runs.sort_by_key(|run| run.run_id);
        runs
    }

    /// Chamado no `welcome`: o servidor já gravou até `recorded`. Devolve, em ordem, o que
    /// falta enviar. Os eventos que ainda estão na fila de saída já estão no `Journal`.
    pub fn resume(&self, outgoing: &mut UnboundedReceiver<DaemonMessage>, recorded: &[LiveRun]) -> Vec<DaemonMessage> {
        let mut live = self.live();
        let mut backlog = Vec::new();
        while let Ok(message) = outgoing.try_recv() {
            let stale = matches!(
                message,
                DaemonMessage::Event { .. } | DaemonMessage::McpRequest { .. } | DaemonMessage::AttachmentUpload { .. }
            );
            if !stale {
                backlog.push(message);
            }
        }
        // Um pedido que a conexão antiga levou sem resposta vai de novo, sem repetir o que já esperava na fila.
        let mut pending: Vec<(i64, i64)> = live.downloads.keys().copied().collect();
        pending.sort_unstable();
        for (run_id, attachment_id) in pending {
            let request = DaemonMessage::AttachmentRequest { run_id, attachment_id };
            if !backlog.contains(&request) {
                backlog.push(request);
            }
        }
        let mut run_ids: Vec<i64> = live.journals.keys().copied().collect();
        run_ids.sort_unstable();
        for run_id in run_ids {
            let known = recorded.iter().find(|run| run.run_id == run_id);
            let journal = live.journals.get_mut(&run_id).expect("id vem das chaves");
            journal.confirm(known.map_or(0, |run| run.last_sequence));
            backlog.extend(journal.unacked.iter().map(|(sequence, event)| DaemonMessage::Event {
                run_id,
                sequence: *sequence,
                event: event.clone(),
            }));
            if journal.is_done() {
                live.journals.remove(&run_id);
            }
        }
        backlog
    }

    fn record(&self, run_id: i64, event: RunEvent) {
        let mut live = self.live();
        let Some(journal) = live.journals.get_mut(&run_id) else {
            return;
        };
        journal.last += 1;
        let sequence = journal.last;
        journal.ended |= matches!(event, RunEvent::Finished { .. });
        journal.unacked.push_back((sequence, event.clone()));
        let _ = self.out.send(DaemonMessage::Event {
            run_id,
            sequence,
            event,
        });
    }

    fn persist(&self, live: &Live) {
        let mut runs: Vec<_> = live.runs.iter().collect();
        runs.sort_by_key(|(id, _)| **id);
        let runs: Vec<_> = runs
            .into_iter()
            .map(|(id, process)| serde_json::json!({ "id": id, "root": process.root, "since": process.since }))
            .collect();
        let instance_url = self.paths.load().ok().and_then(|config| config.instance_url);
        let state = serde_json::json!({
            "pid": std::process::id(),
            "instance_url": instance_url,
            "connected": live.connected,
            "since": live.since,
            "runs": runs,
        });
        if let Err(error) = std::fs::write(self.paths.state(), state.to_string()) {
            tracing::warn!("não gravei o state.json: {error}");
        }
    }

    /// Desfaz o que o `Run` reservou e o recusa.
    fn abort(&self, run_id: i64, reason: RejectReason, detail: Option<String>) {
        self.release(run_id);
        self.live().journals.remove(&run_id);
        self.reject(run_id, reason, detail);
    }

    fn reject(&self, run_id: i64, reason: RejectReason, detail: Option<String>) {
        let _ = self.out.send(DaemonMessage::RunRejected { run_id, reason, detail });
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Journal {
    fn confirm(&mut self, sequence: i64) {
        while self.unacked.front().is_some_and(|(number, _)| *number <= sequence) {
            self.unacked.pop_front();
        }
    }

    fn is_done(&self) -> bool {
        self.ended && self.unacked.is_empty()
    }
}

impl Emitter {
    /// Todo evento do `Run` passa aqui, já trocado. Um `part.delta` que pode começar um valor espera o resto.
    fn send(&mut self, event: RunEvent) {
        match event {
            RunEvent::PartDelta { index, text } => self.delta(index, &text),
            event => {
                match event {
                    RunEvent::PartClosed { index, .. } => self.release(index),
                    RunEvent::Finished { .. } => {
                        let held: Vec<u32> = self.held.keys().copied().collect();
                        held.into_iter().for_each(|index| self.release(index));
                    }
                    _ => {}
                }
                let event = self.redaction.event(event);
                self.runner.record(self.run_id, event);
            }
        }
    }

    fn delta(&mut self, index: u32, text: &str) {
        let pending = self.held.remove(&index).unwrap_or_default() + text;
        let (ready, rest) = self.redaction.stream(&pending);
        if !rest.is_empty() {
            self.held.insert(index, rest.to_owned());
        }
        if !ready.is_empty() {
            self.part_delta(index, ready);
        }
    }

    fn release(&mut self, index: u32) {
        if let Some(piece) = self.held.remove(&index) {
            self.part_delta(index, self.redaction.before_cut(&piece));
        }
    }

    fn part_delta(&self, index: u32, text: String) {
        self.runner.record(self.run_id, RunEvent::PartDelta { index, text });
    }

    fn open(&self, key: &str) {
        let mut live = self.runner.live();
        live.open.entry(self.run_id).or_default().push(key.to_owned());
    }

    fn close(&self, key: &str) {
        if let Some(keys) = self.runner.live().open.get_mut(&self.run_id) {
            keys.retain(|open| open != key);
        }
    }
}

fn tool_error(message: &str) -> Value {
    json!({ "isError": true, "content": [{ "type": "text", "text": message }] })
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs())
}

fn kill_group(pid: Option<u32>) {
    if let Some(pid) = pid.and_then(|pid| i32::try_from(pid).ok()) {
        // SAFETY: `killpg` só envia o sinal ao grupo que o `claude` criou com `process_group(0)`.
        unsafe { libc::killpg(pid, libc::SIGKILL) };
    }
}

/// Os pedidos nativos que esperam a decisão de um humano, por chave.
#[derive(Default)]
pub struct Waiting(HashMap<String, Value>);

impl Waiting {
    pub fn ask(&mut self, key: &str, request: Value) {
        self.0.insert(key.to_owned(), request);
    }

    /// A resposta só vai à CLI para uma chave aberta, e a chave fecha com ela.
    pub fn decide(
        &mut self,
        translator: &mut dyn Adapter,
        key: &str,
        decision: Decision,
        message: Option<&str>,
    ) -> Option<Vec<String>> {
        let request = self.0.remove(key)?;
        Some(translator.reply(&request, decision, message))
    }

    /// Parar recusa cada pedido aberto.
    pub fn stop(&mut self, translator: &mut dyn Adapter) -> Vec<(String, Vec<String>)> {
        self.0
            .drain()
            .map(|(key, request)| (key, translator.reply(&request, Decision::Reject, Some(STOPPED))))
            .collect()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

async fn converse(
    mut child: Child,
    mut translator: Box<dyn Adapter>,
    emitter: &mut Emitter,
    stop: &Notify,
    decisions: &mut UnboundedReceiver<Verdict>,
) -> Conversation {
    let mut stdin = child.stdin.take();
    let mut lines = BufReader::new(child.stdout.take().expect("stdout em pipe")).lines();
    let stderr = tokio::spawn(read_tail(
        child.stderr.take().expect("stderr em pipe"),
        emitter.redaction.clone(),
    ));
    for line in translator.opening() {
        write_line(&mut stdin, &line).await;
    }

    let mut window: Option<Instant> = None;
    let mut stopped = false;
    let mut kill_at: Option<Instant> = None;
    let mut waiting = Waiting::default();
    loop {
        let line = tokio::select! {
            line = lines.next_line() => line,
            () = tokio::time::sleep_until(window.unwrap_or_else(Instant::now)), if window.is_some() => {
                translator.flush().into_iter().for_each(|event| emitter.send(event));
                window = None;
                continue;
            }
            () = stop.notified(), if !stopped => {
                stopped = true;
                kill_at = Some(Instant::now() + STOP_GRACE);
                for (key, lines) in waiting.stop(translator.as_mut()) {
                    for line in lines {
                        write_line(&mut stdin, &line).await;
                    }
                    emitter.close(&key);
                }
                for step in translator.interrupt() {
                    match step {
                        Step::Write(line) => write_line(&mut stdin, &line).await,
                        Step::CloseInput => stdin = None,
                        Step::Event(_) | Step::Ask { .. } => {}
                    }
                }
                continue;
            }
            Some((key, decision, message)) = decisions.recv() => {
                match waiting.decide(translator.as_mut(), &key, decision, message.as_deref()) {
                    Some(lines) => {
                        for line in lines {
                            write_line(&mut stdin, &line).await;
                        }
                        emitter.close(&key);
                    }
                    None => tracing::info!("ignoro a decisão da chave `{key}`: não há pedido aberto"),
                }
                continue;
            }
            () = tokio::time::sleep_until(kill_at.unwrap_or_else(Instant::now)), if kill_at.is_some() => {
                kill_group(child.id());
                kill_at = None;
                continue;
            }
        };
        let line = match line {
            Ok(Some(line)) => line,
            Ok(None) => break,
            Err(error) => {
                // Sem a saída o `Run` não anda nem ouve o Parar: o grupo morre já.
                tracing::warn!("não li a saída da CLI ({error}); encerro o grupo");
                kill_group(child.id());
                break;
            }
        };
        let Ok(message) = serde_json::from_str(&line) else {
            continue;
        };
        for step in translator.feed(&message) {
            match step {
                Step::Event(event) => emitter.send(event),
                Step::Ask { request, ask } => {
                    emitter.open(&ask.key);
                    waiting.ask(&ask.key, request);
                    emitter.send(RunEvent::ApprovalRequested(ask));
                }
                Step::Write(line) => write_line(&mut stdin, &line).await,
                Step::CloseInput => {
                    stdin = None;
                    // A CLI sai ao ver o fim da entrada; a que não sai morre com o grupo.
                    kill_at.get_or_insert(Instant::now() + STOP_GRACE);
                }
            }
        }
        window = match (translator.has_pending(), window) {
            (true, None) => Some(Instant::now() + DELTA_WINDOW),
            (true, kept) => kept,
            (false, _) => None,
        };
    }

    // A CLI que fecha a saída e não sai morre com o grupo depois da mesma folga do Parar.
    let status = match tokio::time::timeout(STOP_GRACE, child.wait()).await {
        Ok(status) => status,
        Err(_) => {
            kill_group(child.id());
            child.wait().await
        }
    };
    let stderr = tokio::time::timeout(STDERR_GRACE, stderr)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    if translator.session_lost(&stderr) {
        return Conversation::MissingConversation;
    }
    let exit_code = status.ok().and_then(|status| status.code());
    Conversation::Finished(translator.finish(exit_code, &stderr, stopped))
}

async fn write_line(stdin: &mut Option<ChildStdin>, line: &str) {
    let Some(pipe) = stdin.as_mut() else { return };
    let written = async {
        pipe.write_all(line.as_bytes()).await?;
        pipe.write_all(b"\n").await?;
        pipe.flush().await
    };
    if let Err(error) = written.await {
        tracing::warn!("não escrevi no stdin da CLI: {error}");
        *stdin = None;
    }
}

async fn read_tail(stderr: ChildStderr, redaction: Redaction) -> String {
    let mut tail = String::new();
    let mut stderr = BufReader::new(stderr);
    let mut line = Vec::new();
    while stderr.read_until(b'\n', &mut line).await.is_ok_and(|read| read > 0) {
        let text = String::from_utf8_lossy(&line);
        tail.push_str(&redaction.text(&adapter::strip_ansi(text.trim_end_matches(['\r', '\n']))));
        line.clear();
        tail.push('\n');
        if tail.len() > 2 * STDERR_KEPT {
            let cut = tail.ceil_char_boundary(tail.len() - STDERR_KEPT);
            tail.drain(..cut);
        }
    }
    let cut = tail.ceil_char_boundary(tail.len().saturating_sub(STDERR_KEPT));
    tail.drain(..cut);
    tail
}

fn secrets_of(start: &StartRun) -> Vec<(String, String)> {
    start
        .env
        .0
        .iter()
        .filter(|(name, _)| is_secret_name(name))
        .map(|(name, value)| (name.clone(), value.clone()))
        .collect()
}

fn redaction_of(secrets: &[(String, String)]) -> Redaction {
    Redaction::new(secrets.iter().map(|(name, value)| (name.as_str(), value.as_str())))
}
