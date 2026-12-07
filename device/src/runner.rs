use crate::approval;
use crate::claude::{self, NO_CONVERSATION, Step, Translator};
use crate::config::Paths;
use crate::environment::login_env;
use crate::power;
use regents_protocol::channel::{Autonomy, DaemonMessage, Decision, LiveRun, PendingApproval, RejectReason};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use serde_json::Value;
use std::collections::{HashMap, VecDeque};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin};
use tokio::sync::Notify;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

const DELTA_WINDOW: Duration = Duration::from_millis(100);
const STDERR_GRACE: Duration = Duration::from_secs(2);
const STDERR_KEPT: usize = 4096;
const STOP_GRACE: Duration = Duration::from_secs(10);
const STOPPED: &str = "the Run was stopped";

pub struct StartRun {
    pub run_id: i64,
    pub cli: String,
    pub model: Option<String>,
    pub root: String,
    pub native_session_id: Option<String>,
    pub input: String,
    pub autonomy: Autonomy,
}

struct Process {
    root: PathBuf,
    since: u64,
    pid: Option<u32>,
    stop: Arc<Notify>,
    decisions: UnboundedSender<Verdict>,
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
}

#[derive(Clone)]
pub struct Runner {
    paths: Arc<Paths>,
    out: UnboundedSender<DaemonMessage>,
    live: Arc<Mutex<Live>>,
}

struct Emitter {
    run_id: i64,
    runner: Runner,
}

enum Conversation {
    MissingConversation,
    Finished(Vec<RunEvent>),
}

impl Runner {
    pub fn new(paths: Paths) -> (Self, UnboundedReceiver<DaemonMessage>) {
        let (out, outgoing) = unbounded_channel();
        let runner = Self {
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
            Ok((root, decisions)) => {
                tokio::spawn(self.clone().execute(start, root, decisions));
            }
            Err(reason) => self.reject(start.run_id, reason),
        }
    }

    fn admit(&self, start: &StartRun) -> Result<(PathBuf, UnboundedReceiver<Verdict>), RejectReason> {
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
        if !allowed {
            return Err(RejectReason::RootOutside);
        }
        if start.cli != "claude" {
            return Err(RejectReason::CliUnavailable);
        }
        let mut live = self.live();
        let overlaps = live
            .runs
            .values()
            .any(|run| run.root.starts_with(&root) || root.starts_with(&run.root));
        if overlaps {
            return Err(RejectReason::RootBusy);
        }
        let (decisions, verdicts) = unbounded_channel();
        live.runs.insert(
            start.run_id,
            Process {
                root: root.clone(),
                since: unix_now(),
                pid: None,
                stop: Arc::default(),
                decisions,
            },
        );
        live.journals.insert(start.run_id, Journal::default());
        if live.awake.is_none() {
            live.awake = power::hold();
        }
        self.persist(&live);
        Ok((root, verdicts))
    }

    async fn execute(self, start: StartRun, root: PathBuf, mut decisions: UnboundedReceiver<Verdict>) {
        let env = login_env().await;
        let mut emitter = Emitter {
            run_id: start.run_id,
            runner: self.clone(),
        };
        let stop = self.live().runs.get(&start.run_id).map(|process| process.stop.clone());
        let stop = stop.unwrap_or_default();
        let spawn = |resume: Option<&str>| {
            let child = claude::command(start.model.as_deref(), resume, start.autonomy, &root, &env).spawn()?;
            self.track(start.run_id, child.id());
            Ok::<_, std::io::Error>(child)
        };
        let mut resume = start.native_session_id.clone();
        let mut child = match spawn(resume.as_deref()) {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!("não iniciei o `claude`: {error}");
                self.release(start.run_id);
                self.live().journals.remove(&start.run_id);
                return self.reject(start.run_id, RejectReason::CliUnavailable);
            }
        };
        let last_events = loop {
            let resuming = resume.is_some();
            match converse(child, &start.input, resuming, &mut emitter, &stop, &mut decisions).await {
                Conversation::Finished(events) => break events,
                Conversation::MissingConversation => {
                    tracing::info!("o `claude` não achou a conversa; rodo de novo sem `--resume`");
                    resume = None;
                    child = match spawn(None) {
                        Ok(child) => child,
                        Err(error) => break failed(format!("não iniciei o `claude`: {error}")),
                    };
                }
            }
        };
        self.release(start.run_id);
        last_events.into_iter().for_each(|event| emitter.send(event));
    }

    fn release(&self, run_id: i64) {
        let mut live = self.live();
        live.runs.remove(&run_id);
        live.open.remove(&run_id);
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
        live.runs.drain().for_each(|(_, process)| kill_group(process.pid));
        live.awake = None;
        live.connected = false;
        self.persist(&live);
    }

    pub fn set_connected(&self, connected: bool) {
        let mut live = self.live();
        live.connected = connected;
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
            if !matches!(message, DaemonMessage::Event { .. }) {
                backlog.push(message);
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

    fn reject(&self, run_id: i64, reason: RejectReason) {
        let _ = self.out.send(DaemonMessage::RunRejected { run_id, reason });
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
    fn send(&mut self, event: RunEvent) {
        self.runner.record(self.run_id, event);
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

fn failed(error: String) -> Vec<RunEvent> {
    vec![RunEvent::Finished {
        result: FinishResult::Failed,
        exit_code: None,
        error: Some(error),
        tokens: Tokens {
            input: 0,
            cache_write: 0,
            cache_read: 0,
            output: 0,
        },
    }]
}

async fn converse(
    mut child: Child,
    input: &str,
    resuming: bool,
    emitter: &mut Emitter,
    stop: &Notify,
    decisions: &mut UnboundedReceiver<Verdict>,
) -> Conversation {
    let mut stdin = child.stdin.take();
    let mut lines = BufReader::new(child.stdout.take().expect("stdout em pipe")).lines();
    let stderr = tokio::spawn(read_tail(child.stderr.take().expect("stderr em pipe")));
    write_line(&mut stdin, &claude::user_message(input)).await;

    let mut translator = Translator::default();
    let mut window: Option<Instant> = None;
    let mut stopped = false;
    let mut kill_at: Option<Instant> = None;
    let mut requests: HashMap<String, Value> = HashMap::new();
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
                for (key, request) in requests.drain() {
                    write_line(&mut stdin, &approval::reply(&request, Decision::Reject, Some(STOPPED))).await;
                    emitter.close(&key);
                }
                write_line(&mut stdin, &claude::interrupt()).await;
                continue;
            }
            Some((key, decision, message)) = decisions.recv() => {
                match requests.remove(&key) {
                    Some(request) => {
                        write_line(&mut stdin, &approval::reply(&request, decision, message.as_deref())).await;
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
        let Ok(Some(line)) = line else { break };
        let Ok(message) = serde_json::from_str(&line) else {
            continue;
        };
        for step in translator.feed(&message) {
            match step {
                Step::Event(event) => emitter.send(event),
                Step::Ask { request, ask } => {
                    emitter.open(&ask.key);
                    requests.insert(ask.key.clone(), request);
                    emitter.send(RunEvent::ApprovalRequested(ask));
                }
                Step::CloseInput => stdin = None,
            }
        }
        window = match (translator.has_pending(), window) {
            (true, None) => Some(Instant::now() + DELTA_WINDOW),
            (true, kept) => kept,
            (false, _) => None,
        };
    }

    let status = child.wait().await;
    let stderr = tokio::time::timeout(STDERR_GRACE, stderr)
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    if resuming && !translator.started() && stderr.contains(NO_CONVERSATION) {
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
        tracing::warn!("não escrevi no stdin do `claude`: {error}");
        *stdin = None;
    }
}

async fn read_tail(stderr: ChildStderr) -> String {
    let mut tail = String::new();
    let mut lines = BufReader::new(stderr).lines();
    while let Ok(Some(line)) = lines.next_line().await {
        tail.push_str(&line);
        tail.push('\n');
        if tail.len() > 2 * STDERR_KEPT {
            let cut = tail.ceil_char_boundary(tail.len() - STDERR_KEPT);
            tail.drain(..cut);
        }
    }
    tail
}
