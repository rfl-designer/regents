use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::sync::Mutex as AsyncMutex;
use tokio::sync::mpsc::{UnboundedSender, unbounded_channel};

const TOKEN: &str = "token-secreto-do-device";

#[derive(Default)]
struct Plan {
    unauthorized: bool,
    welcome_runs: Vec<Value>,
    drop_after_events: Option<usize>,
}

impl Plan {
    fn welcome(runs: Vec<Value>) -> Self {
        Self {
            welcome_runs: runs,
            ..Self::default()
        }
    }

    fn dropping_after(events: usize) -> Self {
        Self {
            drop_after_events: Some(events),
            ..Self::default()
        }
    }

    fn unauthorized() -> Self {
        Self {
            unauthorized: true,
            ..Self::default()
        }
    }
}

struct Shared {
    plans: Mutex<VecDeque<Plan>>,
    inbox: Mutex<Vec<(usize, Value)>>,
    pushed: AsyncMutex<tokio::sync::mpsc::UnboundedReceiver<Value>>,
    connections: AtomicUsize,
}

struct Instance {
    url: String,
    shared: Arc<Shared>,
    push: UnboundedSender<Value>,
}

impl Instance {
    fn start(plans: Vec<Plan>) -> Self {
        let (push, pushed) = unbounded_channel();
        let shared = Arc::new(Shared {
            plans: Mutex::new(plans.into()),
            inbox: Mutex::default(),
            pushed: AsyncMutex::new(pushed),
            connections: AtomicUsize::new(0),
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/api/device/channel", get(channel))
            .with_state(shared.clone());
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                axum::serve(listener, app).await.unwrap();
            });
        });
        Self { url, shared, push }
    }

    fn send(&self, message: Value) {
        self.push.send(message).unwrap();
    }

    fn inbox(&self) -> Vec<(usize, Value)> {
        self.shared.inbox.lock().unwrap().clone()
    }

    fn wait_until(&self, what: &str, found: impl Fn(&[(usize, Value)]) -> bool) -> Vec<(usize, Value)> {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let inbox = self.inbox();
            if found(&inbox) {
                return inbox;
            }
            assert!(Instant::now() < deadline, "esperava {what}; chegou {inbox:#?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn wait_for_hello(&self, connection: usize) -> Value {
        let inbox = self.wait_until("o hello", |inbox| {
            inbox
                .iter()
                .any(|(index, m)| *index == connection && m["type"] == "hello")
        });
        let (_, hello) = inbox
            .iter()
            .find(|(index, m)| *index == connection && m["type"] == "hello")
            .unwrap();
        hello.clone()
    }

    fn wait_for_events(&self, connection: usize, count: usize) -> Vec<i64> {
        let inbox = self.wait_until(&format!("{count} eventos na conexão {connection}"), |inbox| {
            sequences(inbox, connection).len() >= count
        });
        sequences(&inbox, connection)
    }

    fn finished(&self) -> Value {
        let inbox = self.wait_until("o `finished`", |inbox| {
            inbox.iter().any(|(_, m)| m["event"]["kind"] == "finished")
        });
        let (_, message) = inbox.iter().find(|(_, m)| m["event"]["kind"] == "finished").unwrap();
        message["event"].clone()
    }
}

fn sequences(inbox: &[(usize, Value)], connection: usize) -> Vec<i64> {
    inbox
        .iter()
        .filter(|(index, m)| *index == connection && m["type"] == "run.event")
        .map(|(_, m)| m["sequence"].as_i64().unwrap())
        .collect()
}

async fn channel(State(shared): State<Arc<Shared>>, upgrade: WebSocketUpgrade) -> Response {
    let index = shared.connections.fetch_add(1, Ordering::SeqCst);
    let plan = shared.plans.lock().unwrap().pop_front().unwrap_or_default();
    if plan.unauthorized {
        return StatusCode::UNAUTHORIZED.into_response();
    }
    upgrade.on_upgrade(move |socket| serve(shared, index, socket, plan))
}

async fn serve(shared: Arc<Shared>, index: usize, socket: WebSocket, plan: Plan) {
    let (mut tx, mut rx) = socket.split();
    let mut pushed = shared.pushed.lock().await;
    let mut events = 0;
    loop {
        tokio::select! {
            frame = rx.next() => match frame {
                Some(Ok(Message::Text(text))) => {
                    let message: Value = serde_json::from_str(&text).unwrap();
                    let kind = message["type"].as_str().unwrap().to_owned();
                    shared.inbox.lock().unwrap().push((index, message));
                    if kind == "hello" {
                        let welcome = json!({
                            "type": "welcome", "device": { "id": 7, "name": "Mac do Rafa" }, "runs": plan.welcome_runs,
                        });
                        tx.send(Message::text(welcome.to_string())).await.unwrap();
                    }
                    if kind == "run.event" {
                        events += 1;
                        if plan.drop_after_events == Some(events) {
                            let _ = tx.send(Message::Close(None)).await;
                            return;
                        }
                    }
                }
                Some(Ok(_)) => {}
                _ => return,
            },
            Some(message) = pushed.recv() => {
                if message["type"] == "close" {
                    let _ = tx.send(Message::Close(None)).await;
                    return;
                }
                tx.send(Message::text(message.to_string())).await.unwrap();
            }
        }
    }
}

struct Daemon {
    child: Child,
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Daemon {
    fn exit(&mut self) -> ExitStatus {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(Instant::now() < deadline, "o daemon não saiu");
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

struct Setup {
    home: TempDir,
    state: TempDir,
    tools: TempDir,
    logs: TempDir,
    roots: TempDir,
}

impl Drop for Setup {
    fn drop(&mut self) {
        for pid in self.claude_pids() {
            let _ = Command::new("kill").args(["-KILL", &pid.to_string()]).status();
        }
    }
}

impl Setup {
    fn new(instance: &Instance) -> Self {
        let setup = Self {
            home: TempDir::new().unwrap(),
            state: TempDir::new().unwrap(),
            tools: TempDir::new().unwrap(),
            logs: TempDir::new().unwrap(),
            roots: TempDir::new().unwrap(),
        };
        std::fs::write(
            setup.home.path().join("config.json"),
            json!({ "instance_url": instance.url, "roots": [real(setup.roots.path())] }).to_string(),
        )
        .unwrap();
        std::fs::write(setup.home.path().join("token"), TOKEN).unwrap();
        setup
    }

    fn play(&self, lines: &[Value]) {
        let script = self.logs.path().join("script.ndjson");
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(&script, text.join("\n")).unwrap();
        let env = format!(
            "FAKE_CLAUDE_SCRIPT={}\\0FAKE_CLAUDE_LOG={}\\0",
            script.display(),
            self.log_path().display()
        );
        let shell = self.tools.path().join("shell");
        std::fs::write(&shell, format!("#!/bin/sh\nprintf '{env}'\n")).unwrap();
        std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn log_path(&self) -> PathBuf {
        self.logs.path().join("claude.log")
    }

    fn log(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.log_path()).unwrap_or_default();
        // The fake CLI may be in the middle of a line: that line counts on the next read.
        text.lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    fn claude_pids(&self) -> Vec<i64> {
        let log = self.log();
        let pids = log.iter().filter_map(|entry| entry["pid"].as_i64());
        pids.chain(log.iter().filter_map(|entry| entry["grandchild"].as_i64()))
            .collect()
    }

    fn claude_pid(&self) -> i64 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(pid) = self.claude_pids().first() {
                return *pid;
            }
            assert!(Instant::now() < deadline, "o `claude` falso não subiu");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn grandchild_pid(&self) -> i64 {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(pid) = self.log().iter().find_map(|entry| entry["grandchild"].as_i64()) {
                return pid;
            }
            assert!(Instant::now() < deadline, "o `claude` falso não deixou o `sleep`");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn project(&self) -> PathBuf {
        let dir = self.roots.path().join("projeto");
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn spawn(&self) -> Daemon {
        let path = format!("{}:/usr/bin:/bin", self.tools.path().display());
        let child = Command::new(env!("CARGO_BIN_EXE_regents-device"))
            .arg("run")
            .env("REGENTS_DEVICE_HOME", self.home.path())
            .env("XDG_STATE_HOME", self.state.path())
            .env("HOME", self.home.path())
            .env("PATH", path)
            .env("REGENTS_CLAUDE_BIN", example("fake_claude"))
            .env("SHELL", self.tools.path().join("shell"))
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        Daemon { child }
    }

    fn status(&self) -> String {
        let output = Command::new(env!("CARGO_BIN_EXE_regents-device"))
            .arg("status")
            .env("REGENTS_DEVICE_HOME", self.home.path())
            .output()
            .unwrap();
        String::from_utf8(output.stdout).unwrap()
    }
}

fn example(name: &str) -> PathBuf {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_regents-device"));
    binary.parent().unwrap().join("examples").join(name)
}

fn real(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap().to_str().unwrap().to_owned()
}

fn run_start(run_id: i64, root: &Path) -> Value {
    json!({
        "type": "run.start", "run_id": run_id, "cli": "claude", "model": null,
        "root": root.to_str().unwrap(), "native_session_id": null, "input": "faça o resumo",
        "autonomy": "edits_allowed",
    })
}

fn stream(event: Value) -> Value {
    json!({ "type": "stream_event", "event": event, "parent_tool_use_id": null })
}

fn text_start() -> Value {
    stream(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } }))
}

fn text_delta(text: &str) -> Value {
    stream(json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }))
}

fn init() -> Value {
    json!({ "type": "system", "subtype": "init", "session_id": "sessao-1" })
}

fn result(subtype: &str, tokens: [u64; 4]) -> Value {
    json!({
        "type": "result", "subtype": subtype,
        "usage": {
            "input_tokens": tokens[0], "cache_creation_input_tokens": tokens[1],
            "cache_read_input_tokens": tokens[2], "output_tokens": tokens[3],
        },
    })
}

fn sleep(millis: u64) -> Value {
    json!({ "sleep_ms": millis })
}

/// workdir, started, part.opened e 3 `part.delta`: 6 eventos, os 5 primeiros antes da queda, e depois o `Run` segue vivo por `after_ms`.
fn five_events_then(after: Vec<Value>) -> Vec<Value> {
    let mut script = vec![
        init(),
        text_start(),
        sleep(250),
        text_delta("a"),
        sleep(250),
        text_delta("b"),
        sleep(250),
        text_delta("c"),
        sleep(250),
    ];
    script.extend(after);
    script
}

fn wait_until_gone(pid: i64) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
    {
        assert!(Instant::now() < deadline, "o processo {pid} continua vivo");
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[test]
fn a_drop_resends_the_events_after_the_last_recorded_sequence_in_order() {
    let instance = Instance::start(vec![
        Plan::dropping_after(5),
        Plan::welcome(vec![json!({ "run_id": 5, "last_sequence": 3 })]),
    ]);
    let setup = Setup::new(&instance);
    setup.play(&five_events_then(vec![sleep(3000), result("success", [1, 2, 3, 4])]));
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);

    instance.send(run_start(5, &setup.project()));

    assert_eq!(instance.wait_for_events(0, 5), [1, 2, 3, 4, 5]);
    assert_eq!(instance.wait_for_events(1, 3), [4, 5, 6]);
    assert_eq!(instance.finished()["result"], "completed");
}

#[test]
fn the_hello_after_a_drop_reports_the_live_run_with_the_highest_sent_sequence() {
    let instance = Instance::start(vec![Plan::dropping_after(5), Plan::default()]);
    let setup = Setup::new(&instance);
    setup.play(&five_events_then(vec![sleep(30_000)]));
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);
    assert_eq!(instance.wait_for_hello(0)["runs"], json!([]));

    instance.send(run_start(5, &setup.project()));

    assert_eq!(
        instance.wait_for_hello(1)["runs"],
        json!([{ "run_id": 5, "last_sequence": 6 }])
    );
}

#[test]
fn ack_drops_the_confirmed_events_from_the_resend() {
    let instance = Instance::start(vec![Plan::dropping_after(5), Plan::default()]);
    let setup = Setup::new(&instance);
    setup.play(&five_events_then(vec![sleep(3000), result("success", [1, 2, 3, 4])]));
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);
    instance.send(run_start(5, &setup.project()));
    instance.wait_for_events(0, 4);
    instance.send(json!({ "type": "ack", "run_id": 5, "sequence": 4 }));

    assert_eq!(instance.wait_for_events(0, 5), [1, 2, 3, 4, 5]);

    assert_eq!(instance.wait_for_events(1, 2), [5, 6]);
}

#[test]
fn a_finished_run_with_every_event_acked_leaves_the_hello() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance);
    setup.play(&[
        init(),
        text_start(),
        sleep(250),
        text_delta("a"),
        sleep(250),
        result("success", [1, 2, 3, 4]),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);
    instance.send(run_start(5, &setup.project()));
    assert_eq!(instance.wait_for_events(0, 5), [1, 2, 3, 4, 5]);
    instance.send(json!({ "type": "ack", "run_id": 5, "sequence": 5 }));
    instance.send(json!({ "type": "close" }));

    assert_eq!(instance.wait_for_hello(1)["runs"], json!([]));
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(instance.wait_for_events(1, 0), Vec::<i64>::new());
}

#[test]
fn run_stop_interrupts_the_claude_and_finishes_the_run_as_stopped() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance);
    setup.play(&[
        init(),
        text_start(),
        json!({ "await": "control_response" }),
        result("error_during_execution", [1, 2, 3, 4]),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);
    instance.send(run_start(5, &setup.project()));
    instance.wait_for_events(0, 2);

    instance.send(json!({ "type": "run.stop", "run_id": 5 }));

    assert_eq!(
        instance.finished(),
        json!({
            "kind": "finished", "result": "stopped", "exit_code": 0, "error": null,
            "tokens": { "input": 1, "cache_write": 2, "cache_read": 3, "output": 4 }, "stderr": null,
        })
    );
    let interrupt = setup
        .log()
        .into_iter()
        .find_map(|entry| entry.get("control_response").cloned());
    let interrupt = interrupt.expect("o `claude` recebeu a interrupção");
    assert_eq!(interrupt["type"], "control_request");
    assert_eq!(interrupt["request"], json!({ "subtype": "interrupt" }));
}

#[test]
fn a_claude_that_ignores_the_interrupt_is_killed_after_10_seconds() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance);
    setup.play(&[init(), sleep(60_000)]);
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);
    instance.send(run_start(5, &setup.project()));
    instance.wait_for_events(0, 1);
    let pid = setup.claude_pid();

    let stopped_at = Instant::now();
    instance.send(json!({ "type": "run.stop", "run_id": 5 }));
    let finished = instance.finished();

    assert!(stopped_at.elapsed() >= Duration::from_secs(10), "matou cedo demais");
    assert_eq!(
        finished,
        json!({
            "kind": "finished", "result": "stopped", "exit_code": null, "error": null, "stderr": null,
            "tokens": { "input": 0, "cache_write": 0, "cache_read": 0, "output": 0 },
        })
    );
    wait_until_gone(pid);
}

#[test]
fn run_stop_for_a_run_the_daemon_does_not_have_is_ignored() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance);
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);

    instance.send(json!({ "type": "run.stop", "run_id": 99 }));
    instance.send(json!({ "type": "ping" }));

    instance.wait_until("o pong depois do stop", |inbox| {
        inbox.iter().any(|(_, m)| m["type"] == "pong")
    });
    assert!(instance.inbox().iter().all(|(_, m)| m["type"] != "run.event"));
}

#[test]
fn revoked_with_a_live_run_kills_the_process_deletes_the_token_and_exits_with_1() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance);
    setup.play(&[init(), json!({ "grandchild_sleep_s": 60 }), sleep(60_000)]);
    let mut daemon = setup.spawn();
    instance.wait_for_hello(0);
    instance.send(run_start(5, &setup.project()));
    instance.wait_for_events(0, 1);
    let pid = setup.claude_pid();
    let grandchild = setup.grandchild_pid();

    instance.send(json!({ "type": "revoked" }));

    assert_eq!(daemon.exit().code(), Some(1));
    assert!(!setup.home.path().join("token").exists());
    wait_until_gone(pid);
    wait_until_gone(grandchild);
}

#[test]
fn a_401_on_reconnect_with_a_live_run_does_the_same() {
    let instance = Instance::start(vec![Plan::dropping_after(1), Plan::unauthorized()]);
    let setup = Setup::new(&instance);
    setup.play(&[init(), sleep(60_000)]);
    let mut daemon = setup.spawn();
    instance.wait_for_hello(0);
    instance.send(run_start(5, &setup.project()));
    let pid = setup.claude_pid();

    assert_eq!(daemon.exit().code(), Some(1));
    assert!(!setup.home.path().join("token").exists());
    wait_until_gone(pid);
}

#[test]
fn status_and_state_json_list_the_live_run_with_id_root_and_since() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance);
    setup.play(&[init(), sleep(60_000)]);
    let _daemon = setup.spawn();
    instance.wait_for_hello(0);
    let project = setup.project();
    instance.send(run_start(5, &project));
    instance.wait_for_events(0, 1);

    let state: Value = serde_json::from_slice(&std::fs::read(setup.home.path().join("state.json")).unwrap()).unwrap();
    assert_eq!(state["runs"][0]["id"], 5);
    assert_eq!(state["runs"][0]["root"], real(&project));
    assert!(state["runs"][0]["since"].as_u64().unwrap() > 1_700_000_000);
    let status = setup.status();
    assert!(status.contains(&format!("Run #5 em {}", real(&project))), "{status}");
}
