use crate::claude::{self, NO_CONVERSATION, Step, Translator};
use crate::config::Paths;
use crate::environment::login_env;
use crate::power;
use regents_protocol::channel::{DaemonMessage, RejectReason};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, ChildStderr, ChildStdin};
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};
use tokio::time::Instant;

const DELTA_WINDOW: Duration = Duration::from_millis(100);
const STDERR_GRACE: Duration = Duration::from_secs(2);
const STDERR_KEPT: usize = 4096;

pub struct StartRun {
    pub run_id: i64,
    pub cli: String,
    pub model: Option<String>,
    pub root: String,
    pub native_session_id: Option<String>,
    pub input: String,
}

struct LiveRun {
    root: PathBuf,
}

#[derive(Default)]
struct Live {
    runs: HashMap<i64, LiveRun>,
    awake: Option<Child>,
}

#[derive(Clone)]
pub struct Runner {
    paths: Arc<Paths>,
    out: UnboundedSender<DaemonMessage>,
    live: Arc<Mutex<Live>>,
}

struct Emitter {
    run_id: i64,
    sequence: i64,
    out: UnboundedSender<DaemonMessage>,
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
            Ok(root) => {
                tokio::spawn(self.clone().execute(start, root));
            }
            Err(reason) => self.reject(start.run_id, reason),
        }
    }

    fn admit(&self, start: &StartRun) -> Result<PathBuf, RejectReason> {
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
        live.runs.insert(start.run_id, LiveRun { root: root.clone() });
        if live.awake.is_none() {
            live.awake = power::hold();
        }
        Ok(root)
    }

    async fn execute(self, start: StartRun, root: PathBuf) {
        let env = login_env().await;
        let mut emitter = Emitter {
            run_id: start.run_id,
            sequence: 0,
            out: self.out.clone(),
        };
        let spawn = |resume: Option<&str>| claude::command(start.model.as_deref(), resume, &root, &env).spawn();
        let mut resume = start.native_session_id.clone();
        let mut child = match spawn(resume.as_deref()) {
            Ok(child) => child,
            Err(error) => {
                tracing::warn!("não iniciei o `claude`: {error}");
                self.release(start.run_id);
                return self.reject(start.run_id, RejectReason::CliUnavailable);
            }
        };
        let last_events = loop {
            let resuming = resume.is_some();
            match converse(child, &start.input, resuming, &mut emitter).await {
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
        if live.runs.is_empty() {
            live.awake = None;
        }
    }

    fn reject(&self, run_id: i64, reason: RejectReason) {
        let _ = self.out.send(DaemonMessage::RunRejected { run_id, reason });
    }

    fn live(&self) -> MutexGuard<'_, Live> {
        self.live.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Emitter {
    fn send(&mut self, event: RunEvent) {
        self.sequence += 1;
        let _ = self.out.send(DaemonMessage::Event {
            run_id: self.run_id,
            sequence: self.sequence,
            event,
        });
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

async fn converse(mut child: Child, input: &str, resuming: bool, emitter: &mut Emitter) -> Conversation {
    let mut stdin = child.stdin.take();
    let mut lines = BufReader::new(child.stdout.take().expect("stdout em pipe")).lines();
    let stderr = tokio::spawn(read_tail(child.stderr.take().expect("stderr em pipe")));
    write_line(&mut stdin, &claude::user_message(input)).await;

    let mut translator = Translator::default();
    let mut window: Option<Instant> = None;
    loop {
        let line = tokio::select! {
            line = lines.next_line() => line,
            () = tokio::time::sleep_until(window.unwrap_or_else(Instant::now)), if window.is_some() => {
                translator.flush().into_iter().for_each(|event| emitter.send(event));
                window = None;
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
                Step::Reply(reply) => write_line(&mut stdin, &reply).await,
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
    Conversation::Finished(translator.finish(exit_code, &stderr))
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
