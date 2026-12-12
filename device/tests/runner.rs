use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::response::Response;
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;
use tokio::sync::mpsc::{UnboundedReceiver, UnboundedSender, unbounded_channel};

const TOKEN: &str = "token-secreto-do-device";

struct Shared {
    inbox: Mutex<Vec<Value>>,
    /// Os bytes que o servidor falso entrega a um `attachment.request`, por id.
    files: Mutex<std::collections::HashMap<i64, Vec<u8>>>,
    /// Com `true`, o servidor falso responde `tools/list` com nenhuma ferramenta, como o servidor de verdade sem tools.
    mcp_is_empty: std::sync::atomic::AtomicBool,
    /// Com `true`, o servidor falso recusa todo envio de arquivo.
    refuse_uploads: std::sync::atomic::AtomicBool,
    outbox: tokio::sync::Mutex<UnboundedReceiver<Value>>,
}

struct Instance {
    url: String,
    shared: Arc<Shared>,
    push: UnboundedSender<Value>,
}

impl Instance {
    fn start() -> Self {
        let (push, outbox) = unbounded_channel();
        let shared = Arc::new(Shared {
            inbox: Mutex::default(),
            files: Mutex::default(),
            mcp_is_empty: std::sync::atomic::AtomicBool::default(),
            refuse_uploads: std::sync::atomic::AtomicBool::default(),
            outbox: tokio::sync::Mutex::new(outbox),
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

    fn answer_tools_with_none(&self) {
        self.shared
            .mcp_is_empty
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn refuse_uploads(&self) {
        self.shared
            .refuse_uploads
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    fn serve_file(&self, id: i64, bytes: &[u8]) {
        self.shared.files.lock().unwrap().insert(id, bytes.to_vec());
    }

    fn wait_until(&self, what: &str, found: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        self.wait_until_within(Duration::from_secs(20), what, found)
    }

    fn wait_until_within(&self, limit: Duration, what: &str, found: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let deadline = Instant::now() + limit;
        loop {
            let inbox = self.shared.inbox.lock().unwrap().clone();
            if found(&inbox) {
                return inbox;
            }
            assert!(Instant::now() < deadline, "esperava {what}; chegou {inbox:#?}");
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    fn wait_for_hello(&self) {
        self.wait_until("hello", |inbox| inbox.iter().any(|m| m["type"] == "hello"));
    }

    fn wait_for_end(&self, run_id: i64) {
        self.wait_until(&format!("o fim do run {run_id}"), |inbox| {
            inbox.iter().any(|m| ends(m, run_id))
        });
    }

    fn events(&self, run_id: i64) -> Vec<(i64, Value)> {
        self.shared
            .inbox
            .lock()
            .unwrap()
            .iter()
            .filter(|m| m["type"] == "run.event" && m["run_id"] == run_id)
            .map(|m| (m["sequence"].as_i64().unwrap(), m["event"].clone()))
            .collect()
    }

    fn wait_for_hellos(&self, count: usize) -> Vec<Value> {
        let inbox = self.wait_until("os hellos", |inbox| {
            inbox.iter().filter(|m| m["type"] == "hello").count() >= count
        });
        inbox.into_iter().filter(|m| m["type"] == "hello").collect()
    }

    fn drop_connection(&self) {
        self.send(json!({ "type": "test.close" }));
    }

    fn approvals(&self, run_id: i64, count: usize) -> Vec<Value> {
        let events = |inbox: &[Value]| -> Vec<Value> {
            inbox
                .iter()
                .filter(|m| m["type"] == "run.event" && m["run_id"] == run_id)
                .map(|m| m["event"].clone())
                .filter(|event| event["kind"] == "approval.requested")
                .collect()
        };
        let inbox = self.wait_until(&format!("{count} approval.requested"), |inbox| {
            events(inbox).len() >= count
        });
        events(&inbox)
    }

    fn decide(&self, run_id: i64, key: &Value, decision: &str, message: Option<&str>) {
        self.send(json!({
            "type": "approval.decided", "run_id": run_id, "key": key,
            "decision": decision, "message": message,
        }));
    }

    fn run_events(&self, run_id: i64) -> Vec<(i64, Value)> {
        self.wait_for_end(run_id);
        self.events(run_id)
    }

    fn rejection(&self, run_id: i64) -> Value {
        self.wait_for_end(run_id);
        let inbox = self.shared.inbox.lock().unwrap();
        let rejected = inbox
            .iter()
            .find(|m| m["type"] == "run.rejected" && m["run_id"] == run_id);
        rejected.expect("o run foi aceito").clone()
    }
}

fn ends(message: &Value, run_id: i64) -> bool {
    message["run_id"] == run_id
        && (message["type"] == "run.rejected"
            || (message["type"] == "run.event" && message["event"]["kind"] == "finished"))
}

async fn channel(State(shared): State<Arc<Shared>>, upgrade: WebSocketUpgrade) -> Response {
    upgrade.on_upgrade(move |socket| serve(shared, socket))
}

async fn serve(shared: Arc<Shared>, socket: WebSocket) {
    let (mut tx, mut rx) = socket.split();
    let mut outbox = shared.outbox.lock().await;
    loop {
        tokio::select! {
            frame = rx.next() => match frame {
                Some(Ok(Message::Text(text))) => {
                    let message: Value = serde_json::from_str(&text).unwrap();
                    let is_hello = message["type"] == "hello";
                    let requested = (message["type"] == "attachment.request")
                        .then(|| (message["run_id"].clone(), message["attachment_id"].clone()));
                    let mcp_answer = (shared.mcp_is_empty.load(std::sync::atomic::Ordering::Relaxed)
                        && message["type"] == "mcp.request")
                        .then(|| {
                            json!({
                                "type": "mcp.response", "run_id": message["run_id"],
                                "request_id": message["request_id"], "result": { "tools": [] },
                            })
                        });
                    let stored = (message["type"] == "attachment.upload" && message["last"] == true).then(|| {
                        let refused = shared.refuse_uploads.load(std::sync::atomic::Ordering::Relaxed);
                        match refused {
                            true => json!({
                                "type": "attachment.upload_failed", "run_id": message["run_id"],
                                "upload_id": message["upload_id"], "reason": "no room",
                            }),
                            false => json!({
                                "type": "attachment.stored", "run_id": message["run_id"],
                                "upload_id": message["upload_id"],
                                "attachment_id": 900 + message["upload_id"].as_i64().unwrap(),
                            }),
                        }
                    });
                    shared.inbox.lock().unwrap().push(message);
                    if let Some(stored) = stored {
                        tx.send(Message::text(stored.to_string())).await.unwrap();
                    }
                    if let Some(answer) = mcp_answer {
                        tx.send(Message::text(answer.to_string())).await.unwrap();
                    }
                    if let Some((run_id, attachment_id)) = requested {
                        for reply in attachment_replies(&shared, run_id, &attachment_id) {
                            tx.send(Message::text(reply.to_string())).await.unwrap();
                        }
                    }
                    if is_hello {
                        let welcome = json!({ "type": "welcome", "device": { "id": 7, "name": "Mac" }, "runs": [] });
                        tx.send(Message::text(welcome.to_string())).await.unwrap();
                    }
                }
                Some(Ok(_)) => {}
                _ => return,
            },
            Some(message) = outbox.recv() => {
                if message["type"] == "test.close" {
                    return;
                }
                tx.send(Message::text(message.to_string())).await.unwrap();
            }
        }
    }
}

/// Os quadros que o servidor responde a um pedido: os pedaços de 4 bytes do arquivo, ou a falha.
fn attachment_replies(shared: &Shared, run_id: Value, attachment_id: &Value) -> Vec<Value> {
    use base64::Engine as _;
    let files = shared.files.lock().unwrap();
    let Some(bytes) = attachment_id.as_i64().and_then(|id| files.get(&id)) else {
        return vec![json!({ "type": "attachment.failed", "run_id": run_id, "attachment_id": attachment_id })];
    };
    let pieces: Vec<&[u8]> = bytes.chunks(4).collect();
    pieces
        .iter()
        .enumerate()
        .map(|(index, piece)| {
            json!({
                "type": "attachment.chunk", "run_id": run_id, "attachment_id": attachment_id,
                "index": index, "last": index + 1 == pieces.len(),
                "data": base64::engine::general_purpose::STANDARD.encode(piece),
            })
        })
        .collect()
}

struct Daemon {
    child: Child,
}

impl Daemon {
    /// O `SIGTERM` que o launchd ou o systemd mandam.
    fn terminate(&mut self) {
        Command::new("kill").arg(self.child.id().to_string()).status().unwrap();
        self.child.wait().unwrap();
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

struct Setup {
    home: TempDir,
    state: TempDir,
    tools: TempDir,
    logs: TempDir,
    roots: TempDir,
    /// O `TMPDIR` do daemon: a pasta dos anexos de cada `Run` nasce aqui.
    scratch: TempDir,
    /// O pid do último daemon que `spawn` iniciou.
    daemon_pid: std::cell::Cell<u32>,
    claude: PathBuf,
}

impl Setup {
    fn new(instance: &Instance) -> Self {
        let setup = Self {
            home: TempDir::new().unwrap(),
            state: TempDir::new().unwrap(),
            tools: TempDir::new().unwrap(),
            logs: TempDir::new().unwrap(),
            roots: TempDir::new().unwrap(),
            scratch: TempDir::new().unwrap(),
            daemon_pid: std::cell::Cell::default(),
            claude: example("fake_claude"),
        };
        let root = real(setup.roots.path());
        std::fs::write(
            setup.home.path().join("config.json"),
            json!({ "instance_url": instance.url, "roots": [root] }).to_string(),
        )
        .unwrap();
        std::fs::write(setup.home.path().join("token"), TOKEN).unwrap();
        setup.play_with(&fixture("huge"), &[]);
        setup
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.tools.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn play_with(&self, script: &Path, extra: &[(&str, &str)]) {
        let mut env = format!(
            "FAKE_CLAUDE_SCRIPT={}\\0FAKE_CLAUDE_LOG={}\\0FOO=bar\\0",
            script.display(),
            self.log_path().display()
        );
        for (name, value) in extra {
            env.push_str(&format!("{name}={value}\\0"));
        }
        self.script("shell", &format!("printf '{env}'"));
    }

    fn play(&self, script: &Path) {
        self.play_with(script, &[]);
    }

    fn play_in_root(&self, fixture: &Path) {
        let text = std::fs::read_to_string(fixture)
            .unwrap()
            .replace("__ROOT__", &real(self.roots.path()));
        let path = self.logs.path().join(fixture.file_name().unwrap());
        std::fs::write(&path, text).unwrap();
        self.play(&path);
    }

    fn play_lines(&self, lines: &[Value]) {
        let path = self.logs.path().join(format!("script-{}.ndjson", lines.len()));
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        std::fs::write(&path, text.join("\n")).unwrap();
        self.play(&path);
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

    fn invocations(&self) -> Vec<Value> {
        self.log()
            .into_iter()
            .filter(|entry| entry["args"].is_array())
            .collect()
    }

    /// A pasta dos anexos do `Run`: no `TMPDIR` do daemon, com o pid dele e o id do `Run`.
    fn run_folder(&self, run_id: i64) -> PathBuf {
        PathBuf::from(real(self.scratch.path())).join(format!("regents-run-{}-{run_id}", self.daemon_pid.get()))
    }

    fn dir(&self, name: &str) -> PathBuf {
        let dir = self.roots.path().join(name);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn spawn(&self) -> Daemon {
        self.spawn_with(&self.claude)
    }

    fn spawn_with(&self, claude: &Path) -> Daemon {
        let path = format!("{}:/usr/bin:/bin", self.tools.path().display());
        let child = Command::new(env!("CARGO_BIN_EXE_regents-device"))
            .arg("run")
            .env("REGENTS_DEVICE_HOME", self.home.path())
            .env("XDG_STATE_HOME", self.state.path())
            .env("HOME", self.home.path())
            .env("PATH", path)
            .env("REGENTS_CLAUDE_BIN", claude)
            .env("REGENTS_CODEX_BIN", claude)
            .env("REGENTS_AGY_BIN", claude)
            .env("TMPDIR", self.scratch.path())
            .env("SHELL", self.tools.path().join("shell"))
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
        self.daemon_pid.set(child.id());
        Daemon { child }
    }

    fn cli(&self, args: &[&str]) {
        let status = Command::new(env!("CARGO_BIN_EXE_regents-device"))
            .args(args)
            .env("REGENTS_DEVICE_HOME", self.home.path())
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success());
    }
}

fn example(name: &str) -> PathBuf {
    let binary = PathBuf::from(env!("CARGO_BIN_EXE_regents-device"));
    binary.parent().unwrap().join("examples").join(name)
}

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures/claude")
        .join(format!("{name}.ndjson"))
}

fn recorded(cli: &str, name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(cli)
        .join(format!("{name}.ndjson"))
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

fn with(mut message: Value, field: &str, value: Value) -> Value {
    message[field] = value;
    message
}

fn init(session: &str) -> Value {
    json!({ "type": "system", "subtype": "init", "session_id": session })
}

fn success(tokens: [u64; 4]) -> Value {
    json!({
        "type": "result", "subtype": "success",
        "usage": {
            "input_tokens": tokens[0], "cache_creation_input_tokens": tokens[1],
            "cache_read_input_tokens": tokens[2], "output_tokens": tokens[3],
        },
    })
}

fn stream(event: Value) -> Value {
    json!({ "type": "stream_event", "event": event, "parent_tool_use_id": null })
}

fn text_delta(text: &str) -> Value {
    stream(json!({ "type": "content_block_delta", "index": 0, "delta": { "type": "text_delta", "text": text } }))
}

fn assert_numbered_from_one(events: &[(i64, Value)]) {
    let numbers: Vec<i64> = events.iter().map(|(sequence, _)| *sequence).collect();
    assert_eq!(numbers, (1..=events.len() as i64).collect::<Vec<_>>());
}

fn finished(events: &[(i64, Value)]) -> &Value {
    let (_, last) = events.last().unwrap();
    assert_eq!(last["kind"], "finished");
    last
}

fn shape(events: &[(i64, Value)]) -> Vec<String> {
    events
        .iter()
        .filter(|(_, event)| !["part.delta", "usage.updated"].contains(&event["kind"].as_str().unwrap()))
        .map(|(_, event)| {
            let part = &event["part"];
            let name = part["name"].as_str().unwrap_or_default();
            match event["kind"].as_str().unwrap() {
                "part.opened" => format!("opened {} {name}", part["type"].as_str().unwrap())
                    .trim()
                    .to_owned(),
                "part.closed" if part["type"] == "tool" => {
                    format!("closed tool {name} {}", part["state"].as_str().unwrap())
                }
                "part.closed" => format!("closed {}", part["type"].as_str().unwrap()),
                "finished" => format!("finished {}", event["result"].as_str().unwrap()),
                other => other.to_owned(),
            }
        })
        .collect()
}

fn control_responses(setup: &Setup) -> Vec<Value> {
    setup
        .log()
        .into_iter()
        .filter_map(|entry| entry.get("control_response").cloned())
        .collect()
}

#[test]
fn the_full_fixture_becomes_numbered_events_and_every_permission_waits_for_the_server() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("denied"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(5, &setup.dir("projeto")));
    for asked in 1..=5 {
        let approvals = instance.approvals(5, asked);
        instance.decide(5, &approvals[asked - 1]["key"], "reject", Some("nope"));
    }
    let events = instance.run_events(5);

    assert_numbered_from_one(&events);
    assert_eq!(
        events[1].1,
        json!({ "kind": "started", "native_session_id": "810edc52-3ab2-4545-bdff-852fc658c88c" })
    );
    assert_eq!(
        shape(&events),
        [
            "workdir",
            "started",
            "opened reasoning",
            "closed reasoning",
            "opened tool Read",
            "approval.requested",
            "opened tool ToolSearch",
            "closed tool Read failed",
            "closed tool ToolSearch completed",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "opened tool Read",
            "approval.requested",
            "closed tool Read failed",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "opened plan",
            "opened tool Agent",
            "opened tool Bash",
            "approval.requested",
            "closed tool Bash failed",
            "approval.requested",
            "approval.requested",
            "closed tool Agent completed",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "closed plan",
            "finished completed",
        ]
    );
    assert_eq!(
        finished(&events),
        &json!({
            "kind": "finished", "result": "completed", "exit_code": 0, "error": null,
            "tokens": { "input": 10, "cache_write": 45264, "cache_read": 173675, "output": 2038 }, "stderr": null,
        })
    );
    let tools_read = events
        .iter()
        .filter(|(_, e)| e["kind"] == "part.opened" && e["part"]["name"] == "Read");
    assert_eq!(tools_read.count(), 2, "as leituras do subagente ficam de fora");

    let outside = events
        .iter()
        .map(|(_, event)| event)
        .find(|event| event["kind"] == "approval.requested")
        .unwrap();
    assert_eq!(outside["part"], 1);
    assert_eq!(
        outside["action"],
        json!({ "kind": "tool", "name": "Read", "input": { "file_path": "/tmp/projeto/notas.txt" } })
    );
    assert_eq!(outside["reason"], "Path is outside allowed working directories");

    let responses = control_responses(&setup);
    assert_eq!(responses.len(), 5);
    for response in responses {
        assert_eq!(response["type"], "control_response");
        assert_eq!(response["response"]["subtype"], "success");
        assert!(response["response"]["request_id"].as_str().is_some());
        assert_eq!(
            response["response"]["response"],
            json!({ "behavior": "deny", "message": "nope" })
        );
    }
}

fn ask_bash(decision: &str, message: Option<&str>) -> (Value, Value, Vec<(i64, Value)>, Setup) {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("approval"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(6, &setup.dir("projeto")));

    let requested = instance.approvals(6, 1).remove(0);
    std::thread::sleep(Duration::from_millis(300));
    assert!(control_responses(&setup).is_empty(), "o `claude` espera a decisão");
    instance.decide(6, &requested["key"], decision, message);
    let events = instance.run_events(6);
    let response = control_responses(&setup).remove(0);
    (requested, response, events, setup)
}

#[test]
fn a_bash_request_is_asked_with_its_part_command_and_only_the_bash_session_rule() {
    let (requested, _, _, _) = ask_bash("approve_once", None);

    assert_eq!(requested["key"], "c7e1b2bc-a251-4f5a-baeb-477fee236fd4");
    assert_eq!(requested["part"], 0);
    assert_eq!(
        requested["action"],
        json!({ "kind": "command", "command": "ls -la /tmp/projeto/" })
    );
    assert_eq!(requested["reason"], "Listar arquivos do diretório de trabalho");
    assert_eq!(requested["session_rules"], json!(["Bash(ls -la /tmp/projeto/)"]));
}

#[test]
fn approve_once_allows_with_the_original_input() {
    let (_, response, events, _) = ask_bash("approve_once", None);

    assert_eq!(
        response["response"]["response"],
        json!({
            "behavior": "allow",
            "updatedInput": { "command": "ls -la /tmp/projeto/", "description": "Listar arquivos do diretório de trabalho" },
        })
    );
    assert_eq!(finished(&events)["result"], "completed");
}

#[test]
fn approve_run_adds_only_the_bash_rule_to_the_session_and_writes_no_settings_file() {
    let (_, response, _, setup) = ask_bash("approve_run", None);

    let reply = &response["response"]["response"];
    assert_eq!(reply["behavior"], "allow");
    assert_eq!(
        reply["updatedPermissions"],
        json!([{
            "type": "addRules", "behavior": "allow", "destination": "session",
            "rules": [{ "toolName": "Bash", "ruleContent": "ls -la /tmp/projeto/" }],
        }])
    );
    for dir in [
        setup.roots.path().join("projeto"),
        setup.roots.path().to_path_buf(),
        setup.home.path().to_path_buf(),
    ] {
        assert!(!dir.join(".claude").exists(), "{dir:?} ganhou um `.claude`");
    }
}

#[test]
fn reject_denies_with_the_server_message_and_the_run_completes() {
    let (_, response, events, _) = ask_bash("reject", Some("não rode isso"));

    assert_eq!(
        response["response"]["response"],
        json!({ "behavior": "deny", "message": "não rode isso" })
    );
    assert_eq!(finished(&events)["result"], "completed");
}

#[test]
fn an_edit_carries_a_unified_diff_and_a_new_file_is_all_additions() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let project = setup.dir("projeto");
    std::fs::write(project.join("notas.txt"), "um\ndois\ntres\n").unwrap();
    setup.play_in_root(&fixture("approval_edit"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(7, &project));

    let edit = instance.approvals(7, 1).remove(0);
    instance.decide(7, &edit["key"], "approve_once", None);
    let write = instance.approvals(7, 2).remove(1);
    instance.decide(7, &write["key"], "approve_once", None);
    instance.run_events(7);

    let path = format!("{}/projeto/notas.txt", real(setup.roots.path()));
    assert_eq!(
        edit["action"],
        json!({
            "kind": "edit", "path": path, "input": null,
            "diff": format!("--- {path}\n+++ {path}\n@@ -1,3 +1,3 @@\n um\n-dois\n+DOIS\n tres\n"),
        })
    );
    let path = format!("{}/projeto/novo.txt", real(setup.roots.path()));
    assert_eq!(
        write["action"],
        json!({
            "kind": "edit", "path": path, "input": null,
            "diff": format!("--- {path}\n+++ {path}\n@@ -0,0 +1,2 @@\n+a\n+b\n"),
        })
    );
}

#[test]
fn two_open_requests_are_decided_by_key() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("approval_two"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(8, &setup.dir("projeto")));

    let asked = instance.approvals(8, 2);
    assert_eq!(asked[0]["session_rules"], json!([]), "`setMode` fica fora do alcance");
    instance.decide(8, &asked[1]["key"], "reject", Some("só o segundo"));
    instance.decide(8, &asked[0]["key"], "approve_once", None);
    instance.run_events(8);

    let replies: Vec<(Value, Value)> = control_responses(&setup)
        .into_iter()
        .map(|response| {
            let reply = response["response"].clone();
            (reply["request_id"].clone(), reply["response"]["behavior"].clone())
        })
        .collect();
    assert_eq!(
        replies,
        [(json!("req-b"), json!("deny")), (json!("req-a"), json!("allow"))]
    );
}

#[test]
fn a_decision_for_an_unknown_key_is_ignored() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("approval"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(9, &setup.dir("projeto")));

    let asked = instance.approvals(9, 1).remove(0);
    instance.decide(9, &json!("outra-chave"), "approve_once", None);
    instance.decide(99, &asked["key"], "approve_once", None);
    std::thread::sleep(Duration::from_millis(300));
    assert!(control_responses(&setup).is_empty());
    instance.decide(9, &asked["key"], "reject", Some("agora sim"));
    instance.run_events(9);

    assert_eq!(control_responses(&setup).len(), 1);
}

#[test]
fn stopping_the_run_rejects_the_open_request_and_finishes_stopped() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("approval"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(10, &setup.dir("projeto")));

    instance.approvals(10, 1);
    instance.send(json!({ "type": "run.stop", "run_id": 10 }));
    let events = instance.run_events(10);

    assert_eq!(
        control_responses(&setup)[0]["response"]["response"],
        json!({ "behavior": "deny", "message": "the Run was stopped" })
    );
    assert_eq!(finished(&events)["result"], "stopped");
}

#[test]
fn after_a_dropped_connection_hello_lists_the_open_key_and_the_late_decision_frees_claude() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("approval"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(11, &setup.dir("projeto")));
    let asked = instance.approvals(11, 1).remove(0);

    instance.drop_connection();
    let hellos = instance.wait_for_hellos(2);

    assert_eq!(hellos[0]["approvals"], json!([]));
    assert_eq!(hellos[1]["approvals"], json!([{ "run_id": 11, "key": asked["key"] }]));
    instance.decide(11, &asked["key"], "approve_once", None);
    let events = instance.run_events(11);
    assert_eq!(finished(&events)["result"], "completed");
    assert_eq!(
        control_responses(&setup)[0]["response"]["response"]["behavior"],
        "allow"
    );
}

#[test]
fn a_todo_list_opens_one_plan_and_updates_it_with_the_tool_results_kept() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("plan"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(6, &setup.dir("projeto")));
    let asked = instance.approvals(6, 1);
    instance.decide(6, &asked[0]["key"], "reject", None);
    let events = instance.run_events(6);

    assert_numbered_from_one(&events);
    assert_eq!(
        shape(&events),
        [
            "workdir",
            "started",
            "opened reasoning",
            "closed reasoning",
            "opened tool Read",
            "approval.requested",
            "closed tool Read failed",
            "opened tool ToolSearch",
            "closed tool ToolSearch completed",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "opened tool Read",
            "closed tool Read completed",
            "opened plan",
            "plan.updated",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "plan.updated",
            "opened reasoning",
            "closed reasoning",
            "opened tool Agent",
            "closed tool Agent completed",
            "opened reasoning",
            "closed reasoning",
            "plan.updated",
            "opened tool Bash",
            "closed tool Bash completed",
            "opened text",
            "closed text",
            "closed plan",
            "finished completed",
        ]
    );
    let plan_part = |event: &Value| event["part"]["items"].clone();
    let opened = events.iter().find(|(_, e)| e["part"]["type"] == "plan").unwrap();
    let items = plan_part(&opened.1);
    assert_eq!(
        items,
        json!([
            { "text": "Ler dados.csv com subagente", "state": "pending" },
            { "text": "Listar arquivos com ls", "state": "pending" },
        ])
    );
    let closing = events.iter().rev().find(|(_, e)| e["part"]["type"] == "plan").unwrap();
    let last_update = events.iter().rev().find(|(_, e)| e["kind"] == "plan.updated").unwrap();
    assert_eq!(
        last_update.1["items"],
        json!([
            { "text": "Ler notas.txt", "state": "completed" },
            { "text": "Ler dados.csv com subagente", "state": "completed" },
        ])
    );
    assert_eq!(plan_part(&closing.1), last_update.1["items"]);
    assert_eq!(opened.1["index"], closing.1["index"]);
    let read = events
        .iter()
        .map(|(_, event)| event)
        .find(|event| event["part"]["name"] == "Read" && event["part"]["state"] == "completed")
        .unwrap();
    assert!(read["part"]["output"].as_str().unwrap().contains("Lista de compras"));
    assert_eq!(control_responses(&setup).len(), 1);
}

#[test]
fn a_tool_output_over_64_kb_keeps_the_first_and_last_32_kb_and_a_marker() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(7, &setup.dir("projeto")));
    let events = instance.run_events(7);

    let output = events
        .iter()
        .map(|(_, event)| event)
        .find(|event| event["kind"] == "part.closed")
        .unwrap()["part"]["output"]
        .as_str()
        .unwrap()
        .to_owned();
    let full: String = (0..5000).map(|line| format!("linha {line:05} xxxxxxx\n")).collect();
    let marker = "\n[… 34464 bytes cortados …]\n";
    assert_eq!(
        output,
        format!("{}{marker}{}", &full[..32768], &full[full.len() - 32768..])
    );
    assert_eq!(finished(&events)["result"], "completed");
}

#[test]
fn text_deltas_are_grouped_in_windows_of_100_ms() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        stream(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } })),
        text_delta("a"),
        text_delta("b"),
        text_delta("c"),
        json!({ "sleep_ms": 400 }),
        text_delta("d"),
        text_delta("e"),
        stream(json!({ "type": "content_block_stop", "index": 0 })),
        success([1, 2, 3, 4]),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(8, &setup.dir("projeto")));
    let events = instance.run_events(8);

    assert_numbered_from_one(&events);
    let kinds: Vec<&Value> = events.iter().map(|(_, event)| event).collect();
    assert_eq!(
        kinds[2],
        &json!({ "kind": "part.opened", "index": 0, "part": { "type": "text", "text": "" } })
    );
    assert_eq!(kinds[3], &json!({ "kind": "part.delta", "index": 0, "text": "abc" }));
    assert_eq!(kinds[4], &json!({ "kind": "part.delta", "index": 0, "text": "de" }));
    assert_eq!(
        kinds[5],
        &json!({ "kind": "part.closed", "index": 0, "part": { "type": "text", "text": "abcde" } })
    );
    assert_eq!(kinds.len(), 7);
}

#[test]
fn rejects_a_symlink_that_leaves_the_roots_and_a_missing_folder() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let outside = TempDir::new().unwrap();
    let link = setup.roots.path().join("atalho");
    std::os::unix::fs::symlink(outside.path(), &link).unwrap();
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &link));
    instance.send(run_start(2, &setup.roots.path().join("sumiu")));

    assert_eq!(
        instance.rejection(1),
        json!({ "type": "run.rejected", "run_id": 1, "reason": "root_outside" })
    );
    assert_eq!(
        instance.rejection(2),
        json!({ "type": "run.rejected", "run_id": 2, "reason": "root_missing" })
    );
    assert!(instance.events(1).is_empty() && instance.events(2).is_empty());
}

#[test]
fn rejects_when_the_claude_binary_is_missing() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let _daemon = setup.spawn_with(&setup.tools.path().join("nao-existe"));
    instance.wait_for_hello();

    instance.send(run_start(3, &setup.dir("projeto")));

    assert_eq!(instance.rejection(3)["reason"], "cli_unavailable");
}

#[test]
fn a_folder_overlapping_a_live_run_is_busy_until_that_run_ends() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), json!({ "sleep_ms": 1500 }), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let parent = setup.dir("projeto");
    let child = setup.dir("projeto/sub");

    instance.send(run_start(1, &parent));
    instance.wait_until("o started", |inbox| {
        inbox.iter().any(|m| m["event"]["kind"] == "started")
    });
    instance.send(run_start(2, &child));
    instance.send(run_start(3, setup.roots.path()));
    let sibling = setup.dir("irmao");
    instance.send(run_start(4, &sibling));

    assert_eq!(instance.rejection(2)["reason"], "root_busy");
    assert_eq!(instance.rejection(3)["reason"], "root_busy");
    assert_eq!(finished(&instance.run_events(4))["result"], "completed");
    assert_eq!(finished(&instance.run_events(1))["result"], "completed");

    instance.send(run_start(5, &parent));
    assert_eq!(finished(&instance.run_events(5))["result"], "completed");
    assert!(instance.events(2).is_empty());
}

#[test]
fn roots_remove_takes_effect_on_the_next_run_without_restarting() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), json!({ "sleep_ms": 800 }), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let root = setup.dir("projeto");

    instance.send(run_start(1, &root));
    instance.wait_until("o started", |inbox| {
        inbox.iter().any(|m| m["event"]["kind"] == "started")
    });
    setup.cli(&["roots", "remove", setup.roots.path().to_str().unwrap()]);
    assert_eq!(finished(&instance.run_events(1))["result"], "completed");
    instance.send(run_start(2, &root));

    assert_eq!(instance.rejection(2)["reason"], "root_outside");
}

#[test]
fn passes_model_resume_cwd_environment_and_input_to_claude() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let (first, second) = (setup.dir("a"), setup.dir("b"));

    instance.send(with(run_start(1, &first), "model", json!("haiku")));
    instance.run_events(1);
    instance.send(with(run_start(2, &second), "native_session_id", json!("sessao-1")));
    instance.run_events(2);

    let common = [
        "-p",
        "--input-format",
        "stream-json",
        "--output-format",
        "stream-json",
        "--verbose",
        "--include-partial-messages",
        "--strict-mcp-config",
        "--allowedTools",
        "mcp__regents",
        "--permission-mode",
        "acceptEdits",
        "--permission-prompt-tool",
        "stdio",
        "--disallowedTools",
        "AskUserQuestion",
    ];
    let with_extra = |extra: [&str; 2], run_id: i64| {
        let config = setup.home.path().join(format!("run-{run_id}.mcp.json"));
        let mcp = ["--mcp-config", config.to_str().unwrap()];
        let folder = setup.run_folder(run_id).display().to_string();
        let attachments = ["--add-dir", folder.as_str()];
        json!(
            [
                common.as_slice(),
                extra.as_slice(),
                mcp.as_slice(),
                attachments.as_slice()
            ]
            .concat()
        )
    };
    let invocations = setup.invocations();
    assert_eq!(invocations[0]["args"], with_extra(["--model", "haiku"], 1));
    assert_eq!(invocations[1]["args"], with_extra(["--resume", "sessao-1"], 2));
    assert_eq!(invocations[0]["cwd"], real(&first));
    assert_eq!(invocations[0]["foo"], "bar");
    let log = setup.log();
    let input = log.iter().find_map(|entry| entry.get("input")).unwrap();
    assert_eq!(
        *input,
        json!({ "type": "user", "message": { "role": "user", "content": "faça o resumo" } })
    );
}

#[test]
fn each_autonomy_level_picks_its_permission_mode() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let levels = [
        ("supervised", "default"),
        ("edits_allowed", "acceptEdits"),
        ("autonomous", "bypassPermissions"),
        ("paranoid", "default"),
    ];

    for (run_id, (level, _)) in (1..).zip(levels) {
        let root = setup.dir(&format!("run-{run_id}"));
        instance.send(with(run_start(run_id, &root), "autonomy", json!(level)));
        instance.run_events(run_id);
    }

    let modes: Vec<Value> = setup
        .invocations()
        .iter()
        .map(|invocation| {
            let args = invocation["args"].as_array().unwrap();
            let position = args.iter().position(|arg| arg == "--permission-mode").unwrap();
            args[position + 1].clone()
        })
        .collect();
    assert_eq!(modes, levels.map(|(_, mode)| json!(mode)));
}

#[test]
fn a_missing_conversation_rejects_the_run_with_session_lost_and_does_not_run_claude_again() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_with(&fixture("huge"), &[("FAKE_CLAUDE_RESUME_FAILS", "1")]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with(
        run_start(1, &setup.dir("projeto")),
        "native_session_id",
        json!("some"),
    ));
    let inbox = instance.wait_until("run.rejected", |inbox| {
        inbox.iter().any(|m| m["type"] == "run.rejected")
    });

    let rejected: Vec<_> = inbox.iter().filter(|m| m["type"] == "run.rejected").collect();
    assert_eq!(rejected.len(), 1);
    assert_eq!(rejected[0]["run_id"], 1);
    assert_eq!(rejected[0]["reason"], "session_lost");
    assert!(
        inbox
            .iter()
            .all(|m| m["type"] != "run.event" || m["event"]["kind"] == "workdir"),
        "no event but the workdir: {inbox:?}"
    );
    std::thread::sleep(Duration::from_millis(500));
    assert_eq!(setup.invocations().len(), 1);
}

#[test]
fn a_process_that_ends_without_a_result_fails_with_the_stderr_tail() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let noise = "x".repeat(700);
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr": noise }),
        json!({ "stderr": "falhou feio" }),
        json!({ "exit": 3 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &setup.dir("projeto")));
    let events = instance.run_events(1);

    let last = finished(&events);
    assert_eq!(last["result"], "failed");
    assert_eq!(last["exit_code"], 3);
    assert_eq!(
        last["tokens"],
        json!({ "input": 0, "cache_write": 0, "cache_read": 0, "output": 0 })
    );
    let error = last["error"].as_str().unwrap();
    assert_eq!(error.chars().count(), 500);
    assert!(error.ends_with("xxx\nfalhou feio"), "{error}");
}

#[test]
fn an_error_result_fails_the_run_with_its_message_cut_to_500_characters() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let result = json!({
        "type": "result", "subtype": "error_during_execution", "is_error": true,
        "errors": ["e".repeat(600)], "usage": { "input_tokens": 1, "output_tokens": 2 },
    });
    setup.play_lines(&[init("s-1"), result]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &setup.dir("projeto")));
    let events = instance.run_events(1);

    let last = finished(&events);
    assert_eq!(last["result"], "failed");
    assert_eq!(last["error"], "e".repeat(500));
    assert_eq!(
        last["tokens"],
        json!({ "input": 1, "cache_write": 0, "cache_read": 0, "output": 2 })
    );
}

#[test]
fn a_success_result_flagged_as_an_error_fails_the_run() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let result = json!({
        "type": "result", "subtype": "success", "is_error": true,
        "result": "Your apiKeyHelper script is failing", "usage": { "input_tokens": 0, "output_tokens": 0 },
    });
    setup.play_lines(&[init("s-1"), result]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &setup.dir("projeto")));
    let events = instance.run_events(1);

    let last = finished(&events);
    assert_eq!(last["result"], "failed");
    assert_eq!(last["error"], "Your apiKeyHelper script is failing");
}

const VAULT_TOKEN: &str = "demo-tok-AMORA-93";

fn streamed(events: &[(i64, Value)]) -> String {
    events
        .iter()
        .filter(|(_, event)| event["kind"] == "part.delta")
        .map(|(_, event)| event["text"].as_str().unwrap())
        .collect()
}

fn with_vault_token(run_id: i64, root: &Path) -> Value {
    with(run_start(run_id, root), "env", json!({ "VAULT_TOKEN": VAULT_TOKEN }))
}

#[test]
fn an_agent_secret_is_masked_in_stderr_error_and_tool_output_and_never_reaches_the_server() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let tool_use = json!({ "type": "assistant", "message": { "role": "assistant", "content": [
        { "type": "tool_use", "id": "t-1", "name": "Bash", "input": { "command": format!("echo {VAULT_TOKEN}") } },
    ] } });
    let tool_result = json!({ "type": "user", "message": { "role": "user", "content": [
        { "type": "tool_result", "tool_use_id": "t-1", "content": format!("saida: {VAULT_TOKEN}") },
    ] } });
    let result = json!({
        "type": "result", "subtype": "error_during_execution", "is_error": true,
        "errors": [format!("token {VAULT_TOKEN} vencido")],
        "usage": { "input_tokens": 1, "output_tokens": 2 },
    });
    setup.play_lines(&[
        init("s-1"),
        tool_use,
        tool_result,
        json!({ "stderr": format!("apiKeyHelper: {VAULT_TOKEN} vencido") }),
        result,
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with_vault_token(1, &setup.dir("projeto")));
    let events = instance.run_events(1);

    let last = finished(&events);
    assert_eq!(last["result"], "failed");
    assert_eq!(last["stderr"], "apiKeyHelper: *** vencido");
    assert_eq!(last["error"], "token *** vencido");
    let tool = events
        .iter()
        .map(|(_, event)| event)
        .find(|event| event["kind"] == "part.closed" && event["part"]["type"] == "tool")
        .expect("a ferramenta fechou");
    assert_eq!(tool["part"]["output"], "saida: ***");
    let sent = serde_json::to_string(&*instance.shared.inbox.lock().unwrap()).unwrap();
    assert!(!sent.contains(VAULT_TOKEN), "o segredo saiu do daemon: {sent}");
}

#[test]
fn a_secret_split_between_two_text_deltas_is_masked_before_it_leaves_the_daemon() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        stream(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } })),
        text_delta("demo-tok-AM"),
        json!({ "sleep_ms": 400 }),
        text_delta("ORA-93 fim"),
        stream(json!({ "type": "content_block_stop", "index": 0 })),
        success([1, 2, 3, 4]),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with_vault_token(2, &setup.dir("projeto")));
    let events = instance.run_events(2);

    assert_eq!(streamed(&events), "*** fim");
    let sent = serde_json::to_string(&*instance.shared.inbox.lock().unwrap()).unwrap();
    assert!(!sent.contains(VAULT_TOKEN), "o segredo saiu do daemon: {sent}");
}

#[test]
fn a_secret_split_around_another_event_is_masked_before_it_leaves_the_daemon() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let usage = json!({ "type": "assistant", "message": {
        "role": "assistant", "content": [
            { "type": "tool_use", "id": "t-1", "name": "Bash", "input": { "command": "ls" } },
        ],
    } });
    setup.play_lines(&[
        init("s-1"),
        stream(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } })),
        text_delta("demo-tok-AM"),
        usage,
        text_delta("ORA-93 fim"),
        stream(json!({ "type": "content_block_stop", "index": 0 })),
        success([1, 2, 3, 4]),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with_vault_token(2, &setup.dir("projeto")));
    let events = instance.run_events(2);

    assert!(
        events
            .iter()
            .any(|(_, event)| event["kind"] == "part.opened" && event["part"]["type"] == "tool"),
        "{events:?}"
    );
    assert_eq!(streamed(&events), "*** fim");
}

#[test]
fn the_start_of_a_secret_that_never_ends_is_masked_when_the_run_ends() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        stream(json!({ "type": "content_block_start", "index": 0, "content_block": { "type": "text", "text": "" } })),
        text_delta("a chave é demo-tok-AMORA-9"),
        success([1, 2, 3, 4]),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with_vault_token(2, &setup.dir("projeto")));

    assert_eq!(streamed(&instance.run_events(2)), "a chave é ***");
}

#[test]
fn a_secret_with_many_lines_is_masked_in_the_stderr() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr": "chave recusada:\n-----BEGIN KEY-----\nAMORA93AMORA93\n-----END KEY-----" }),
        json!({ "exit": 1 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with(
        run_start(3, &setup.dir("projeto")),
        "env",
        json!({ "DEPLOY_KEY": "-----BEGIN KEY-----\nAMORA93AMORA93\n-----END KEY-----\n" }),
    ));
    let events = instance.run_events(3);

    assert_eq!(finished(&events)["stderr"], "chave recusada:\n***\n***\n***");
}

#[test]
fn a_secret_posted_through_the_regents_bridge_is_masked_before_it_leaves_the_daemon() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let talk = json!({ "mcp": [
        { "jsonrpc": "2.0", "id": 1, "method": "tools/call",
          "params": { "name": "post_message", "arguments": { "text": format!("o token é {VAULT_TOKEN}") } } },
    ] });
    setup.play_lines(&[init("s-1"), talk, success([1, 0, 0, 1])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with_vault_token(3, &setup.dir("projeto")));
    let inbox = instance.wait_until("mcp.request", |inbox| inbox.iter().any(|m| m["type"] == "mcp.request"));
    let request = inbox.iter().find(|m| m["type"] == "mcp.request").unwrap();
    assert_eq!(request["params"]["arguments"]["text"], "o token é ***");
    instance.send(json!({
        "type": "mcp.response", "run_id": 3, "request_id": request["request_id"],
        "result": { "content": [{ "type": "text", "text": "ok" }] },
    }));
    instance.run_events(3);
    let sent = serde_json::to_string(&*instance.shared.inbox.lock().unwrap()).unwrap();
    assert!(!sent.contains(VAULT_TOKEN), "o segredo saiu do daemon: {sent}");
}

#[test]
fn a_secret_shorter_than_8_characters_is_not_masked() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr": "pin 1234 recusado" }),
        json!({ "exit": 1 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with(
        run_start(3, &setup.dir("projeto")),
        "env",
        json!({ "APP_PIN": "1234" }),
    ));
    let events = instance.run_events(3);

    assert_eq!(finished(&events)["stderr"], "pin 1234 recusado");
}

#[test]
fn the_stderr_of_a_failed_run_has_no_ansi_escape_sequences() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr": "\u{1b}[31mERROR\u{1b}[0m codex: \u{1b}[2mfalhou\u{1b}[0m" }),
        json!({ "exit": 2 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(4, &setup.dir("projeto")));
    let events = instance.run_events(4);

    assert_eq!(finished(&events)["stderr"], "ERROR codex: falhou");
}

#[test]
fn a_secret_with_a_color_in_the_middle_is_masked_even_where_the_stderr_is_cut() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    // O corte de 8 KB cai logo depois do `demo-tok-`.
    let noise = "x".repeat(8192 - "AMORA-93\n".len());
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr": format!("demo-tok-\u{1b}[31mAMORA-93\u{1b}[0m{noise}") }),
        json!({ "exit": 2 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(with_vault_token(4, &setup.dir("projeto")));
    let events = instance.run_events(4);

    assert_eq!(finished(&events)["stderr"], format!("***{noise}"));
}

#[test]
fn a_byte_that_is_not_utf_8_does_not_end_the_stderr() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr_byte": 1 }),
        json!({ "stderr": "o motivo" }),
        json!({ "exit": 2 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(4, &setup.dir("projeto")));
    let events = instance.run_events(4);

    assert_eq!(finished(&events)["stderr"], "\u{fffd}\no motivo");
}

#[test]
fn the_stderr_sent_is_the_last_8_kb_cut_at_a_character() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let noise = "ç".repeat(6000);
    setup.play_lines(&[
        init("s-1"),
        json!({ "stderr": format!("{noise}FIM") }),
        json!({ "exit": 1 }),
    ]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(5, &setup.dir("projeto")));
    let events = instance.run_events(5);

    let stderr = finished(&events)["stderr"].as_str().unwrap();
    assert!(stderr.len() <= 8192, "{} bytes", stderr.len());
    assert!(stderr.len() > 8000, "{} bytes", stderr.len());
    assert!(stderr.ends_with("FIM"), "{stderr}");
}

#[test]
fn a_cli_that_writes_a_line_that_is_not_utf8_and_hangs_still_ends_its_run() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[]);
    setup.script("surda", "printf '\\377\\376\\n'\nexec sleep 60");
    let _daemon = setup.spawn_with(&setup.tools.path().join("surda"));
    instance.wait_for_hello();

    instance.send(run_start(1, &setup.dir("projeto")));
    let events = instance.run_events(1);
    assert_eq!(finished(&events)["result"], "failed");
}

#[test]
fn the_machine_stays_awake_only_while_a_run_is_alive() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let holder = format!(
        "echo $$ > {dir}/holder.pid\necho \"$@\" > {dir}/holder.args\nexec sleep 60",
        dir = setup.logs.path().display()
    );
    setup.script("caffeinate", &holder);
    setup.script("systemd-inhibit", &holder);
    setup.play_lines(&[init("s-1"), json!({ "sleep_ms": 1200 }), success([0, 0, 0, 0])]);
    let daemon = setup.spawn();
    instance.wait_for_hello();
    let alive = |pid: &str| {
        Command::new("kill")
            .args(["-0", pid])
            .stderr(Stdio::null())
            .status()
            .unwrap()
            .success()
    };

    instance.send(run_start(1, &setup.dir("projeto")));
    let pid_file = setup.logs.path().join("holder.pid");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !pid_file.exists() {
        assert!(Instant::now() < deadline, "o inibidor não subiu");
        std::thread::sleep(Duration::from_millis(20));
    }
    let pid = std::fs::read_to_string(&pid_file).unwrap().trim().to_owned();
    assert!(alive(&pid));
    if cfg!(target_os = "macos") {
        let args = std::fs::read_to_string(setup.logs.path().join("holder.args")).unwrap();
        assert_eq!(args.trim(), format!("-i -w {}", daemon.child.id()));
    }

    instance.run_events(1);

    let deadline = Instant::now() + Duration::from_secs(10);
    while alive(&pid) {
        assert!(Instant::now() < deadline, "o inibidor não foi solto");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn the_run_gets_the_regents_bridge_the_enabled_local_servers_and_the_secrets() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    let config = setup.home.path().join("config.json");
    let mut saved: Value = serde_json::from_str(&std::fs::read_to_string(&config).unwrap()).unwrap();
    saved["mcp_servers"] = json!({
        "figma": { "command": "figma-mcp", "args": ["--stdio"] },
        "notas": { "command": "notas-mcp" },
    });
    std::fs::write(&config, saved.to_string()).unwrap();
    let script = setup.logs.path().join("mcp.ndjson");
    let talk = json!({ "mcp": [
        { "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } },
        { "jsonrpc": "2.0", "method": "notifications/initialized" },
        { "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": "read_messages", "arguments": {} } },
        { "jsonrpc": "2.0", "id": 3, "method": "resources/list" },
    ] });
    let lines = [init("sessao-1"), talk, success([1, 0, 0, 1])];
    std::fs::write(&script, lines.map(|line| line.to_string()).join("\n")).unwrap();
    setup.play_with(&script, &[("FAKE_CLAUDE_ENV", "GITHUB_TOKEN,ANTHROPIC_API_KEY")]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    assert_eq!(
        instance.wait_for_hellos(1)[0]["inventory"]["mcp_servers"],
        json!(["figma", "notas"])
    );

    let start = with(run_start(5, &root), "device_mcp", json!(["figma", "inexistente"]));
    let env = json!({ "GITHUB_TOKEN": "segredo", "ANTHROPIC_API_KEY": "troca-de-login" });
    instance.send(with(start, "env", env));

    let inbox = instance.wait_until("mcp.request", |inbox| inbox.iter().any(|m| m["type"] == "mcp.request"));
    let request = inbox.iter().find(|m| m["type"] == "mcp.request").unwrap();
    assert_eq!(request["run_id"], 5);
    assert_eq!(request["method"], "tools/call");
    assert_eq!(request["params"]["name"], "read_messages");
    instance.send(json!({
        "type": "mcp.response", "run_id": 5, "request_id": request["request_id"],
        "result": { "content": [{ "type": "text", "text": "oi" }] },
    }));
    instance.run_events(5);

    let log = setup.log();
    let found = log.iter().find(|entry| entry.get("mcp_config").is_some()).unwrap();
    let servers = found["mcp_config"]["mcpServers"].as_object().unwrap();
    assert_eq!(servers.keys().collect::<Vec<_>>(), ["figma", "regents"]);
    assert_eq!(servers["figma"], json!({ "command": "figma-mcp", "args": ["--stdio"] }));
    assert_eq!(found["env"], json!({ "GITHUB_TOKEN": "segredo" }));
    let replies = &log.iter().find_map(|entry| entry.get("mcp_replies")).unwrap();
    assert_eq!(replies[0]["result"]["serverInfo"]["name"], "regents");
    assert_eq!(replies[1]["result"]["content"][0]["text"], "oi");
    assert_eq!(replies[2]["error"]["code"], -32601);
    assert!(!setup.home.path().join("run-5.sock").exists());
    assert!(!setup.home.path().join("run-5.mcp.json").exists());
}

#[test]
fn a_dropped_connection_fails_the_waiting_tool_call() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    let talk = json!({ "mcp": [
        { "jsonrpc": "2.0", "id": 1, "method": "tools/call", "params": { "name": "post_message" } },
    ] });
    setup.play_lines(&[init("sessao-1"), talk, success([1, 0, 0, 1])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(6, &root));
    instance.wait_until("mcp.request", |inbox| inbox.iter().any(|m| m["type"] == "mcp.request"));

    instance.drop_connection();
    instance.run_events(6);

    let log = setup.log();
    let replies = log.iter().find_map(|entry| entry.get("mcp_replies")).unwrap();
    assert_eq!(replies[0]["result"]["isError"], true);
}

fn start_cli(run_id: i64, cli: &str, root: &Path, autonomy: &str) -> Value {
    with(
        with(run_start(run_id, root), "cli", json!(cli)),
        "autonomy",
        json!(autonomy),
    )
}

/// Cada linha que o daemon escreveu no `stdin` da CLI, na ordem: a primeira e as respostas aos `await`.
fn written(setup: &Setup) -> Vec<Value> {
    setup
        .log()
        .into_iter()
        .filter_map(|entry| entry.get("input").or(entry.get("control_response")).cloned())
        .collect()
}

fn wait_for_tool(instance: &Instance, run_id: i64, name: &str) {
    instance.wait_until(&format!("a parte {name}"), |inbox| {
        inbox
            .iter()
            .any(|m| m["run_id"] == run_id && m["event"]["kind"] == "part.opened" && m["event"]["part"]["name"] == name)
    });
}

#[test]
fn a_supervised_codex_run_opens_its_thread_strict_and_waits_for_each_approval_by_key() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_with(
        &recorded("codex", "approval"),
        &[("HOME", setup.home.path().to_str().unwrap())],
    );
    let skill = setup.home.path().join(".agents/skills/caveman");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "---\nname: caveman\n---").unwrap();
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(start_cli(20, "codex", &setup.dir("projeto"), "supervised"));

    let asked = instance.approvals(20, 1).remove(0);
    assert_eq!(asked["key"], "0");
    assert_eq!(
        asked["action"],
        json!({ "kind": "tool", "name": "mcp__spike__ping", "input": {} })
    );
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(written(&setup).len(), 4, "o `codex` espera a decisão");
    instance.decide(20, &asked["key"], "reject", None);
    let asked = instance.approvals(20, 2).remove(1);
    assert_eq!(asked["key"], "1");
    assert_eq!(asked["action"]["kind"], "command");
    assert!(asked["part"].is_u64());
    instance.decide(20, &asked["key"], "approve_once", None);
    let events = instance.run_events(20);

    let lines = written(&setup);
    assert_eq!(lines[0]["method"], "initialize");
    assert_eq!(lines[1], json!({ "method": "initialized" }));
    let thread = &lines[2]["params"];
    assert_eq!(lines[2]["method"], "thread/start");
    assert_eq!(
        (
            &thread["approvalPolicy"],
            &thread["sandbox"],
            &thread["approvalsReviewer"]
        ),
        (&json!("untrusted"), &json!("read-only"), &json!("user"))
    );
    assert_eq!(thread["cwd"], real(&setup.dir("projeto")));
    assert_eq!(
        thread["config"]["skills"]["config"],
        json!([{ "path": setup.home.path().join(".agents/skills/caveman/SKILL.md"), "enabled": false }])
    );
    let regents = &thread["config"]["mcp_servers"]["regents"];
    assert_eq!(regents["default_tools_approval_mode"], "approve");
    assert_eq!(lines[3]["method"], "turn/start");
    assert_eq!(lines[3]["params"]["input"][0]["text"], "faça o resumo");
    assert_eq!(
        lines[4],
        json!({ "id": 0, "result": { "action": "decline", "content": null } })
    );
    assert_eq!(lines[5], json!({ "id": 1, "result": { "decision": "accept" } }));
    assert_eq!(lines.len(), 6);

    assert_eq!(
        events[1].1,
        json!({ "kind": "started", "native_session_id": "01a2537c-3526-7b20-b10e-ca1ba2809f4c" })
    );
    assert_eq!(
        shape(&events),
        [
            "workdir",
            "started",
            "opened text",
            "closed text",
            "opened tool mcp__spike__ping",
            "approval.requested",
            "closed tool mcp__spike__ping failed",
            "opened tool Bash",
            "approval.requested",
            "closed tool Bash completed",
            "opened tool Bash",
            "closed tool Bash completed",
            "opened text",
            "closed text",
            "finished completed",
        ]
    );
    let last = finished(&events);
    assert_eq!(last["result"], "completed");
    assert!(last["tokens"]["output"].as_u64().unwrap() > 0);
    assert_numbered_from_one(&events);
}

#[test]
fn stopping_a_codex_run_interrupts_its_turn_and_finishes_stopped() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&recorded("codex", "interrupt"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(start_cli(21, "codex", &setup.dir("projeto"), "autonomous"));

    wait_for_tool(&instance, 21, "Bash");
    instance.send(json!({ "type": "run.stop", "run_id": 21 }));
    let events = instance.run_events(21);

    let lines = written(&setup);
    let thread = &lines[2]["params"];
    assert_eq!(
        (&thread["approvalPolicy"], &thread["sandbox"]),
        (&json!("never"), &json!("danger-full-access"))
    );
    let interrupt = lines.last().unwrap();
    assert_eq!(interrupt["method"], "turn/interrupt");
    assert_eq!(interrupt["params"]["threadId"], "01a2537c-f7f6-72a3-8dca-2211775a1142");
    assert_eq!(interrupt["params"]["turnId"], "01a2537c-f9de-78a3-99bd-9a78fffc0d43");
    assert_eq!(finished(&events)["result"], "stopped");
}

#[test]
fn a_codex_resume_continues_the_thread_and_a_missing_one_is_session_lost() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&recorded("codex", "resume"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let thread = "01a2537d-50e1-78c3-bbad-c0c8f6e03432";
    let start = start_cli(22, "codex", &setup.dir("projeto"), "edits_allowed");
    instance.send(with(start, "native_session_id", json!(thread)));
    let events = instance.run_events(22);

    let lines = written(&setup);
    assert_eq!(lines[2]["method"], "thread/resume");
    assert_eq!(lines[2]["params"]["threadId"], thread);
    assert_eq!(lines[2]["params"]["sandbox"], "workspace-write");
    assert_eq!(lines[3]["params"]["threadId"], thread);
    assert_eq!(events[1].1["native_session_id"], thread);
    assert_eq!(finished(&events)["result"], "completed");

    setup.play(&recorded("codex", "lost"));
    let start = start_cli(23, "codex", &setup.dir("outro"), "edits_allowed");
    instance.send(with(
        start,
        "native_session_id",
        json!("01a2537c-0000-7000-8000-000000000000"),
    ));
    assert_eq!(instance.rejection(23)["reason"], "session_lost");
    let events = instance.events(23);
    assert_eq!(workdirs(&events), events, "só o workdir saiu antes da recusa");
}

#[test]
fn an_agy_run_rejects_a_foreign_mcp_by_itself_and_asks_each_command() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&recorded("agy", "permission"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(start_cli(24, "agy", &setup.dir("projeto"), "edits_allowed"));

    let asked = instance.approvals(24, 1).remove(0);
    assert_eq!(asked["key"], "jetski-acp-front:3");
    assert!(
        asked["action"]["command"]
            .as_str()
            .unwrap()
            .starts_with("pwd && git rev-parse")
    );
    assert!(asked["part"].is_u64());
    instance.decide(24, &asked["key"], "approve_once", None);
    let asked = instance.approvals(24, 2).remove(1);
    assert_eq!(
        asked["action"]["command"],
        "printf 'oi\\n' > hello2.txt && cat hello2.txt"
    );
    instance.decide(24, &asked["key"], "reject", None);
    let events = instance.run_events(24);

    let lines = written(&setup);
    assert_eq!(lines[0]["method"], "initialize");
    assert_eq!(lines[1]["method"], "session/new");
    assert_eq!(lines[1]["params"]["cwd"], real(&setup.dir("projeto")));
    assert_eq!(lines[2]["method"], "session/prompt");
    let outcome = |line: &Value| (line["id"].clone(), line["result"]["outcome"]["optionId"].clone());
    assert_eq!(
        outcome(&lines[3]),
        (json!("jetski-acp-front:2"), json!("deny")),
        "MCP fora da lista"
    );
    assert_eq!(outcome(&lines[4]), (json!("jetski-acp-front:3"), json!("allow")));
    assert_eq!(outcome(&lines[5]), (json!("jetski-acp-front:4"), json!("deny")));
    assert_eq!(lines.len(), 6);
    assert_eq!(instance.approvals(24, 2).len(), 2, "o MCP de fora não chega ao humano");

    assert_eq!(
        events[1].1,
        json!({ "kind": "started", "native_session_id": "9d962027-425c-4499-9123-a489dd87c45d" })
    );
    let shape = shape(&events);
    assert!(shape.contains(&"opened tool mcp__spike__ping".to_owned()), "{shape:?}");
    assert!(shape.contains(&"opened text".to_owned()), "{shape:?}");
    let last = finished(&events);
    assert_eq!(last["result"], "completed");
    assert_eq!(
        last["tokens"],
        json!({ "input": 26942, "cache_write": 0, "cache_read": 40292, "output": 796 })
    );
    assert_numbered_from_one(&events);
}

#[test]
fn stopping_an_agy_run_cancels_the_session_and_finishes_stopped() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&recorded("agy", "cancel"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(start_cli(25, "agy", &setup.dir("projeto"), "autonomous"));

    wait_for_tool(&instance, 25, "Bash");
    instance.send(json!({ "type": "run.stop", "run_id": 25 }));
    let events = instance.run_events(25);

    let cancel = written(&setup).pop().unwrap();
    assert_eq!(cancel["method"], "session/cancel");
    assert_eq!(cancel["params"]["sessionId"], "0d78047f-4c9d-4a52-b797-4a6d52abd09a");
    assert!(cancel.get("id").is_none(), "é uma notificação");
    assert_eq!(finished(&events)["result"], "stopped");
}

#[test]
fn an_agy_load_skips_the_replayed_history_and_a_missing_session_is_session_lost() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&recorded("agy", "load"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let session = "060ef6d5-efb8-432a-b7d3-c8546e9ac672";
    let start = start_cli(26, "agy", &setup.dir("projeto"), "supervised");
    instance.send(with(start, "native_session_id", json!(session)));
    let events = instance.run_events(26);

    let lines = written(&setup);
    assert_eq!(lines[1]["method"], "session/load");
    assert_eq!(lines[1]["params"]["sessionId"], session);
    let texts: Vec<&Value> = events
        .iter()
        .filter(|(_, event)| event["kind"] == "part.delta")
        .map(|(_, event)| &event["text"])
        .collect();
    assert_eq!(texts, [&json!("FAGOTE")], "o histórico repetido fica fora");
    assert_eq!(finished(&events)["result"], "completed");

    setup.play(&recorded("agy", "lost"));
    let start = start_cli(27, "agy", &setup.dir("outro"), "supervised");
    instance.send(with(
        start,
        "native_session_id",
        json!("00000000-0000-4000-8000-000000000000"),
    ));
    assert_eq!(instance.rejection(27)["reason"], "session_lost");
}

fn alive(pid: i64) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(Stdio::null())
        .status()
        .unwrap()
        .success()
}

#[test]
fn a_codex_or_agy_that_ignores_the_stop_dies_with_its_group_after_the_grace() {
    let codex = vec![
        json!({ "id": 1, "result": {} }),
        json!({ "await": "control_response" }),
        json!({ "await": "control_response" }),
        json!({ "id": 2, "result": { "thread": { "id": "t" } } }),
        json!({ "await": "control_response" }),
        json!({ "method": "turn/started", "params": { "turn": { "id": "u" } } }),
    ];
    let agy = vec![
        json!({ "jsonrpc": "2.0", "id": 1, "result": {} }),
        json!({ "await": "control_response" }),
        json!({ "jsonrpc": "2.0", "id": 2, "result": { "sessionId": "s" } }),
        json!({ "await": "control_response" }),
    ];
    for (run_id, cli, mut script) in [(30, "codex", codex), (31, "agy", agy)] {
        let instance = Instance::start();
        let setup = Setup::new(&instance);
        script.extend([json!({ "grandchild_sleep_s": 60 }), json!({ "sleep_ms": 60_000 })]);
        setup.play_lines(&script);
        let _daemon = setup.spawn();
        instance.wait_for_hello();
        instance.send(start_cli(run_id, cli, &setup.dir("projeto"), "supervised"));
        instance.wait_until("o Started", |inbox| {
            inbox
                .iter()
                .any(|m| m["run_id"] == run_id && m["event"]["kind"] == "started")
        });
        // The fake CLI writes its grandchild to the log after the `Run` started.
        let started_by = Instant::now() + Duration::from_secs(10);
        let pids: Vec<i64> = loop {
            let pids: Vec<i64> = setup
                .log()
                .iter()
                .filter_map(|entry| entry["pid"].as_i64().or(entry["grandchild"].as_i64()))
                .collect();
            if pids.len() >= 2 || Instant::now() > started_by {
                break pids;
            }
            std::thread::sleep(Duration::from_millis(50));
        };

        let stopped_at = Instant::now();
        instance.send(json!({ "type": "run.stop", "run_id": run_id }));
        let events = instance.run_events(run_id);

        assert!(
            stopped_at.elapsed() < Duration::from_secs(15),
            "{cli} levou {:?}",
            stopped_at.elapsed()
        );
        assert_eq!(finished(&events)["result"], "stopped", "{cli}");
        assert_eq!(pids.len(), 2, "{cli}: {pids:?}");
        let deadline = Instant::now() + Duration::from_secs(5);
        while pids.iter().any(|pid| alive(*pid)) {
            assert!(
                Instant::now() < deadline,
                "{cli}: um processo do grupo sobreviveu ao Parar"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

fn usage_totals(events: &[(i64, Value)]) -> Vec<Value> {
    events
        .iter()
        .filter(|(_, event)| event["kind"] == "usage.updated")
        .map(|(_, event)| event["tokens"].clone())
        .collect()
}

#[test]
fn a_claude_run_reports_its_running_total_after_every_message_delta() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let transcript = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude-usage.ndjson");
    setup.play(&transcript);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(30, &setup.dir("projeto")));
    let events = instance.run_events(30);

    let totals = usage_totals(&events);
    assert_eq!(
        totals,
        [
            json!({ "input": 2, "cache_write": 14408, "cache_read": 28163, "output": 249 }),
            json!({ "input": 4, "cache_write": 14700, "cache_read": 70734, "output": 371 }),
            json!({ "input": 6, "cache_write": 14861, "cache_read": 113597, "output": 990 }),
        ]
    );
    assert_eq!(&finished(&events)["tokens"], totals.last().unwrap());
    assert_numbered_from_one(&events);
}

#[test]
fn a_claude_message_delta_counts_for_its_own_message_when_two_are_open() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let transcript = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/claude-usage-interleaved.ndjson");
    setup.play(&transcript);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(run_start(32, &setup.dir("projeto")));
    let events = instance.run_events(32);

    assert_eq!(
        usage_totals(&events),
        [
            json!({ "input": 4, "cache_write": 14700, "cache_read": 70734, "output": 265 }),
            json!({ "input": 4, "cache_write": 14700, "cache_read": 70734, "output": 371 }),
            json!({ "input": 6, "cache_write": 14861, "cache_read": 113597, "output": 990 }),
        ]
    );
}

#[test]
fn a_codex_run_reports_its_accumulated_total_after_every_token_update() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&recorded("codex", "resume"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let thread = "01a2537d-50e1-78c3-bbad-c0c8f6e03432";
    let start = start_cli(31, "codex", &setup.dir("projeto"), "edits_allowed");
    instance.send(with(start, "native_session_id", json!(thread)));
    let events = instance.run_events(31);

    let totals = usage_totals(&events);
    assert_eq!(
        totals,
        [
            json!({ "input": 12229, "cache_write": 0, "cache_read": 13440, "output": 5 }),
            json!({ "input": 12451, "cache_write": 0, "cache_read": 38912, "output": 12 }),
        ]
    );
    assert_eq!(&finished(&events)["tokens"], totals.last().unwrap());
}

fn png(name: &str) -> Value {
    json!({ "id": 6, "name": name, "size": 4, "content_type": "image/png" })
}

fn file(id: i64, name: &str, content_type: &str, size: usize) -> Value {
    json!({ "id": id, "name": name, "size": size, "content_type": content_type })
}

/// O `content` da primeira mensagem que o daemon escreveu no `stdin` do `claude`.
fn first_content(setup: &Setup) -> Value {
    written(setup)[0]["message"]["content"].clone()
}

fn add_dir(setup: &Setup) -> PathBuf {
    let args = setup.invocations()[0]["args"].clone();
    let args: Vec<&str> = args
        .as_array()
        .unwrap()
        .iter()
        .map(|arg| arg.as_str().unwrap())
        .collect();
    let at = args
        .iter()
        .position(|arg| *arg == "--add-dir")
        .expect("o `--add-dir` do Run");
    PathBuf::from(args[at + 1])
}

fn attachment_start(root: &Path, files: Vec<Value>) -> Value {
    with(run_start(1, root), "attachments", Value::Array(files))
}

#[test]
fn the_attachments_are_downloaded_outside_the_root_named_in_the_prompt_and_removed_at_the_end() {
    let instance = Instance::start();
    instance.serve_file(5, "olá anexo".as_bytes());
    instance.serve_file(7, b"ruim");
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let root = setup.dir("projeto");
    let files = vec![
        file(5, "nota fiscal.txt", "text/plain", 10),
        file(7, "../../evil.txt", "text/plain", 4),
    ];

    instance.send(attachment_start(&root, files));
    instance.run_events(1);

    let folder = add_dir(&setup);
    assert_eq!(folder, setup.run_folder(1));
    assert!(!folder.starts_with(real(&root)), "a pasta fica fora da raiz");
    assert_eq!(
        setup.log().iter().find_map(|entry| entry.get("add_dir")).unwrap(),
        &json!({ "5-nota_fiscal.txt": "olá anexo", "7-evil.txt": "ruim" }),
        "os bytes já estavam lá quando a CLI abriu"
    );
    let prompt = first_content(&setup);
    let prompt = prompt.as_str().expect("sem imagem o conteúdo é só texto");
    assert!(prompt.starts_with("faça o resumo\n\n## Attachments\n"), "{prompt}");
    assert!(prompt.contains(&format!(
        "- nota fiscal.txt: {}",
        folder.join("5-nota_fiscal.txt").display()
    )));
    assert!(prompt.contains(&format!("- ../../evil.txt: {}", folder.join("7-evil.txt").display())));
    assert!(!folder.exists(), "a pasta some no fim do Run");
    assert_eq!(std::fs::read_dir(&root).unwrap().count(), 0, "nada entra na raiz");
}

#[test]
fn an_attachment_the_server_refuses_is_named_in_the_prompt_and_the_run_goes_on() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(attachment_start(
        &setup.dir("projeto"),
        vec![file(9, "sumiu.pdf", "application/pdf", 10)],
    ));
    let events = instance.run_events(1);

    assert_eq!(finished(&events)["result"], "completed");
    assert!(
        first_content(&setup)
            .as_str()
            .unwrap()
            .contains("- sumiu.pdf: (could not be downloaded)")
    );
}

#[test]
fn the_folder_goes_when_the_run_is_stopped_fails_or_the_daemon_is_terminated() {
    let instance = Instance::start();
    instance.serve_file(5, b"dados");
    let setup = Setup::new(&instance);
    setup.play(&fixture("approval"));
    let mut daemon = setup.spawn();
    instance.wait_for_hello();
    let start = |run_id: i64, root: &Path| {
        with(
            attachment_start(root, vec![file(5, "a.txt", "text/plain", 5)]),
            "run_id",
            json!(run_id),
        )
    };

    instance.send(start(1, &setup.dir("um")));
    instance.approvals(1, 1);
    let folder = setup.run_folder(1);
    assert!(folder.join("5-a.txt").exists(), "a pasta vive enquanto o Run espera");
    instance.send(json!({ "type": "run.stop", "run_id": 1 }));
    let events = instance.run_events(1);
    assert_eq!(finished(&events)["result"], "stopped");
    assert!(!folder.exists(), "parado");

    setup.play_lines(&[json!({ "stderr": "quebrou" }), json!({ "exit": 3 })]);
    instance.send(start(2, &setup.dir("dois")));
    let events = instance.run_events(2);
    assert_eq!(finished(&events)["result"], "failed");
    assert!(!setup.run_folder(2).exists(), "falhou");

    setup.play(&fixture("approval"));
    instance.send(start(3, &setup.dir("tres")));
    instance.approvals(3, 1);
    let folder = setup.run_folder(3);
    assert!(folder.exists());
    daemon.terminate();
    assert!(!folder.exists(), "o SIGTERM do daemon leva a pasta");
}

#[test]
fn a_new_daemon_removes_the_folders_of_daemons_that_died_and_keeps_those_of_live_ones() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let mut dead = Command::new("true").spawn().unwrap();
    dead.wait().unwrap();
    let orphan = setup.scratch.path().join(format!("regents-run-{}-4", dead.id()));
    let alive = setup
        .scratch
        .path()
        .join(format!("regents-run-{}-5", std::process::id()));
    let stranger = setup.scratch.path().join("outra-pasta");
    for folder in [&orphan, &alive, &stranger] {
        std::fs::create_dir_all(folder).unwrap();
        std::fs::write(folder.join("x"), "x").unwrap();
    }

    let _daemon = setup.spawn();
    instance.wait_for_hello();

    assert!(!orphan.exists(), "a pasta de um daemon morto sai na subida");
    assert!(alive.exists(), "a de um daemon vivo fica");
    assert!(stranger.exists(), "o que não tem o prefixo fica");
}

#[test]
fn an_image_goes_in_the_input_of_claude_as_a_base64_block_and_the_other_files_stay_paths() {
    let instance = Instance::start();
    instance.serve_file(6, b"\x89PNG");
    instance.serve_file(5, b"texto");
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(attachment_start(
        &setup.dir("projeto"),
        vec![file(5, "a.txt", "text/plain", 5), png("print.png")],
    ));
    instance.run_events(1);

    let content = first_content(&setup);
    let blocks = content.as_array().expect("com imagem o conteúdo é uma lista de blocos");
    assert_eq!(blocks.len(), 3);
    assert_eq!(blocks[0]["type"], "text");
    let prompt = blocks[0]["text"].as_str().unwrap();
    let listed = prompt
        .lines()
        .find_map(|line| line.strip_prefix("- print.png: "))
        .expect("the prompt lists the image with its path");
    // The image comes right after its path, so the CLI ties each image to its file.
    assert_eq!(blocks[1], json!({ "type": "text", "text": format!("Image: {listed}") }));
    assert_eq!(
        blocks[2],
        json!({ "type": "image", "source": { "type": "base64", "media_type": "image/png", "data": "iVBORw==" } })
    );
}

/// A prova com o `claude` de verdade (gasta tokens do login do dono): `REGENTS_REAL_IMAGE` é um PNG com um texto,
/// `REGENTS_REAL_TEXT` é o texto que ele traz. Roda com `cargo test -p regents-device --test runner -- --ignored real_claude`.
#[test]
#[ignore = "usa o claude real e gasta tokens"]
fn real_claude_reads_the_image_that_the_adapter_puts_in_its_input() {
    let (Ok(image), Ok(text)) = (std::env::var("REGENTS_REAL_IMAGE"), std::env::var("REGENTS_REAL_TEXT")) else {
        panic!("defina REGENTS_REAL_IMAGE e REGENTS_REAL_TEXT");
    };
    let bytes = std::fs::read(image).unwrap();
    let instance = Instance::start();
    instance.serve_file(5, &bytes);
    instance.answer_tools_with_none();
    let setup = Setup::new(&instance);
    setup.script("shell", "exec /usr/bin/env -0");
    let claude = PathBuf::from(
        String::from_utf8(Command::new("which").arg("claude").output().unwrap().stdout)
            .unwrap()
            .trim(),
    );
    let path = std::env::var("PATH").unwrap();
    let child = Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .arg("run")
        .env("REGENTS_DEVICE_HOME", setup.home.path())
        .env("XDG_STATE_HOME", setup.state.path())
        .env("PATH", path)
        .env("TMPDIR", setup.scratch.path())
        .env("REGENTS_CLAUDE_BIN", claude)
        .env("SHELL", setup.tools.path().join("shell"))
        .stderr(Stdio::inherit())
        .spawn()
        .unwrap();
    setup.daemon_pid.set(child.id());
    let _daemon = Daemon { child };
    instance.wait_for_hello();
    let mut start = attachment_start(
        &setup.dir("projeto"),
        vec![file(5, "print.png", "image/png", bytes.len())],
    );
    start["model"] = json!("haiku");
    start["autonomy"] = json!("supervised");
    start["input"] = json!("What text is written in the attached image? Answer with the exact text only.");

    instance.send(start);
    instance.wait_until_within(Duration::from_secs(180), "o fim do run real", |inbox| {
        inbox.iter().any(|m| ends(m, 1))
    });
    let events = instance.events(1);

    assert_eq!(finished(&events)["result"], "completed", "{events:#?}");
    let answer: String = events
        .iter()
        .filter(|(_, event)| event["kind"] == "part.closed")
        .filter_map(|(_, event)| event["part"]["text"].as_str())
        .collect();
    println!("resposta do claude: {answer}");
    let tools: Vec<&Value> = events
        .iter()
        .map(|(_, event)| event)
        .filter(|event| event["kind"] == "part.opened" && event["part"]["name"].is_string())
        .collect();
    assert!(
        tools.is_empty(),
        "o claude leu o arquivo com uma ferramenta em vez de ver a imagem: {tools:?}"
    );
    assert!(answer.contains(&text), "o claude respondeu {answer:?}");
    assert!(!setup.run_folder(1).exists());
}

/// Um `Run` que só chama `post_message` com `attachments`; cada chamada espera a resposta antes da próxima.
fn post_with(setup: &Setup, calls: &[Value]) {
    let messages: Vec<Value> = calls
        .iter()
        .enumerate()
        .map(|(at, arguments)| {
            json!({ "jsonrpc": "2.0", "id": at + 2, "method": "tools/call",
                    "params": { "name": "post_message", "arguments": arguments } })
        })
        .collect();
    let init =
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } });
    let all = [vec![init], messages].concat();
    let talk = json!({ "mcp": all });
    setup.play_lines(&[self::init("sessao-1"), talk, success([1, 0, 0, 1])]);
}

fn replies(setup: &Setup) -> Vec<Value> {
    let log = setup.log();
    log.iter()
        .find_map(|entry| entry.get("mcp_replies"))
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .skip(1)
        .map(|reply| reply["result"].clone())
        .collect()
}

fn uploads(instance: &Instance) -> Vec<Value> {
    instance
        .shared
        .inbox
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m["type"] == "attachment.upload")
        .cloned()
        .collect()
}

fn posts(instance: &Instance) -> Vec<Value> {
    instance
        .shared
        .inbox
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m["type"] == "mcp.request" && m["params"]["name"] == "post_message")
        .cloned()
        .collect()
}

fn answer_posts(instance: &Instance, count: usize) {
    for at in 0..count {
        let inbox = instance.wait_until("o post_message", |inbox| {
            inbox
                .iter()
                .filter(|m| m["type"] == "mcp.request" && m["params"]["name"] == "post_message")
                .count()
                > at
        });
        let request = inbox
            .iter()
            .filter(|m| m["type"] == "mcp.request" && m["params"]["name"] == "post_message")
            .nth(at)
            .unwrap();
        instance.send(json!({
            "type": "mcp.response", "run_id": request["run_id"], "request_id": request["request_id"],
            "result": { "content": [{ "type": "text", "text": "Posted as message 1." }] },
        }));
    }
}

fn sent_bytes(upload: &[Value], name: &str) -> Vec<u8> {
    use base64::Engine as _;
    upload
        .iter()
        .filter(|piece| piece["name"] == name)
        .flat_map(|piece| {
            base64::engine::general_purpose::STANDARD
                .decode(piece["data"].as_str().unwrap())
                .unwrap()
        })
        .collect()
}

#[test]
fn a_file_of_the_root_and_one_of_the_run_folder_go_up_and_the_post_carries_their_ids() {
    let instance = Instance::start();
    instance.serve_file(5, "do anexo".as_bytes());
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    std::fs::write(root.join("saida.txt"), "da raiz").unwrap();
    let big: Vec<u8> = (0..(256 * 1024 + 10))
        .map(|at| u8::try_from(at % 251).unwrap())
        .collect();
    std::fs::create_dir(root.join("sub")).unwrap();
    std::fs::write(root.join("sub/grande.bin"), &big).unwrap();
    post_with(
        &setup,
        &[json!({
            "text": "feito",
            "attachments": ["saida.txt", "sub/../sub/grande.bin", "$ADD_DIR/5-nota.txt"],
            "attachment_ids": [1, 2, 3],
        })],
    );
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(attachment_start(&root, vec![file(5, "nota.txt", "text/plain", 8)]));
    answer_posts(&instance, 1);
    instance.run_events(1);

    let post = &posts(&instance)[0];
    assert_eq!(
        post["params"]["arguments"],
        json!({ "text": "feito", "attachment_ids": [901, 902, 903] }),
        "o servidor vê os ids do daemon, nunca os caminhos nem os ids do `Agent`"
    );
    let sent = uploads(&instance);
    assert_eq!(sent_bytes(&sent, "saida.txt"), b"da raiz");
    assert_eq!(sent_bytes(&sent, "grande.bin"), big);
    assert_eq!(sent_bytes(&sent, "5-nota.txt"), "do anexo".as_bytes());
    let pieces: Vec<(u64, u64, bool)> = sent
        .iter()
        .filter(|piece| piece["name"] == "grande.bin")
        .map(|piece| {
            (
                piece["index"].as_u64().unwrap(),
                piece["upload_id"].as_u64().unwrap(),
                piece["last"] == true,
            )
        })
        .collect();
    assert_eq!(pieces, [(0, 2, false), (1, 2, true)], "pedaços de 256 KiB");
    assert_eq!(replies(&setup)[0]["content"][0]["text"], "Posted as message 1.");
}

#[test]
fn a_path_outside_the_root_and_the_run_folder_is_denied_and_nothing_goes_up() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    let outside = TempDir::new().unwrap();
    let secret = outside.path().join("id_rsa");
    std::fs::write(&secret, "CHAVE PRIVADA").unwrap();
    std::fs::write(root.join("ok.txt"), "ok").unwrap();
    std::os::unix::fs::symlink(&secret, root.join("atalho.txt")).unwrap();
    std::os::unix::fs::symlink(outside.path(), root.join("pasta-fora")).unwrap();
    let secret = secret.to_str().unwrap();
    let denied = [
        json!({ "text": "a", "attachments": [secret] }),
        json!({ "text": "b", "attachments": ["../../../../../../../../../../etc/hosts"] }),
        json!({ "text": "c", "attachments": ["atalho.txt"] }),
        json!({ "text": "d", "attachments": ["pasta-fora/id_rsa"] }),
        json!({ "text": "e", "attachments": ["~/.ssh/id_rsa"] }),
        json!({ "text": "f", "attachments": ["ok.txt", "atalho.txt"] }),
        json!({ "text": "g", "attachments": ["ausente.txt"] }),
        json!({ "text": "h", "attachments": ["."] }),
        json!({ "text": "i", "attachments": [42] }),
    ];
    post_with(&setup, &denied);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &root));
    instance.run_events(1);

    let replies = replies(&setup);
    assert_eq!(replies.len(), denied.len());
    for (at, reply) in replies.iter().enumerate() {
        assert_eq!(reply["isError"], true, "{}: {reply}", denied[at]);
        let text = reply["content"][0]["text"].as_str().unwrap();
        assert!(text.starts_with("Nothing was posted."), "{text}");
        assert!(!text.contains("CHAVE"), "{text}");
    }
    assert!(uploads(&instance).is_empty(), "nenhum byte sobe");
    assert!(posts(&instance).is_empty(), "nenhum post chega ao servidor");
}

#[test]
fn more_than_ten_files_or_one_over_25_mb_are_denied_before_any_upload() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    for at in 0..11 {
        std::fs::write(root.join(format!("{at}.txt")), "x").unwrap();
    }
    let huge = std::fs::File::create(root.join("enorme.bin")).unwrap();
    huge.set_len(25 * 1024 * 1024 + 1).unwrap();
    let exact = std::fs::File::create(root.join("exato.bin")).unwrap();
    exact.set_len(25 * 1024 * 1024).unwrap();
    let eleven: Vec<String> = (0..11).map(|at| format!("{at}.txt")).collect();
    let ten: Vec<String> = (0..10).map(|at| format!("{at}.txt")).collect();
    post_with(
        &setup,
        &[
            json!({ "text": "a", "attachments": eleven }),
            json!({ "text": "b", "attachments": ["0.txt", "enorme.bin"] }),
            json!({ "text": "c", "attachments": ten }),
            json!({ "text": "d", "attachments": ["exato.bin"] }),
        ],
    );
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &root));
    answer_posts(&instance, 2);
    instance.run_events(1);

    let replies = replies(&setup);
    assert_eq!(replies[0]["isError"], true);
    assert!(
        replies[0]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("at most 10")
    );
    assert_eq!(replies[1]["isError"], true);
    assert!(
        replies[1]["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("over 25 MB")
    );
    assert_eq!(replies[2]["isError"], Value::Null, "dez arquivos passam");
    assert_eq!(replies[3]["isError"], Value::Null, "25 MB passam");
    let names: Vec<String> = uploads(&instance)
        .iter()
        .filter(|piece| piece["index"] == 0)
        .map(|piece| piece["name"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(names.len(), 11, "só as duas chamadas válidas subiram: {names:?}");
}

#[test]
fn a_file_the_server_refuses_leaves_the_post_unsent() {
    let instance = Instance::start();
    instance.refuse_uploads();
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    std::fs::write(root.join("a.txt"), "a").unwrap();
    post_with(&setup, &[json!({ "text": "a", "attachments": ["a.txt"] })]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &root));
    instance.run_events(1);

    let reply = &replies(&setup)[0];
    assert_eq!(reply["isError"], true);
    assert!(
        reply["content"][0]["text"]
            .as_str()
            .unwrap()
            .contains("a.txt was refused: no room")
    );
    assert!(posts(&instance).is_empty());
}

#[test]
fn a_post_without_files_goes_as_it_is_but_loses_the_ids_the_agent_made_up() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    post_with(&setup, &[json!({ "text": "oi", "attachment_ids": [7] })]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &root));
    answer_posts(&instance, 1);
    instance.run_events(1);

    assert_eq!(posts(&instance)[0]["params"]["arguments"], json!({ "text": "oi" }));
    assert!(uploads(&instance).is_empty());
}

#[test]
fn fetch_attachment_saves_the_file_in_the_run_folder_once_and_a_refusal_of_the_server_stands() {
    let instance = Instance::start();
    instance.serve_file(7, "já veio".as_bytes());
    instance.serve_file(8, "buscado".as_bytes());
    let setup = Setup::new(&instance);
    let root = setup.dir("projeto");
    let call = |id: i64| {
        json!({ "jsonrpc": "2.0", "id": id + 10, "method": "tools/call",
                "params": { "name": "fetch_attachment", "arguments": { "id": id } } })
    };
    let talk = json!({ "mcp": [
        { "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "protocolVersion": "2025-06-18" } },
        call(7), call(8), call(9), call(10),
    ] });
    setup.play_lines(&[init("sessao-1"), talk, success([1, 0, 0, 1])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let reference = |id: i64, name: &str, size: usize| {
        json!({ "content": [{ "type": "text", "text": "on the server" }],
                "attachment": { "id": id, "name": name, "size": size, "content_type": "text/plain" } })
    };
    let results = [
        reference(7, "antigo.txt", 10),
        reference(8, "novo.txt", 7),
        json!({ "isError": true, "content": [{ "type": "text", "text": "There is no file with that id" }] }),
        reference(10, "sumiu.txt", 3),
    ];

    instance.send(attachment_start(&root, vec![file(7, "antigo.txt", "text/plain", 10)]));
    for (at, result) in results.into_iter().enumerate() {
        let inbox = instance.wait_until("o fetch_attachment", |inbox| {
            inbox
                .iter()
                .filter(|m| m["params"]["name"] == "fetch_attachment")
                .count()
                > at
        });
        let request = inbox
            .iter()
            .filter(|m| m["params"]["name"] == "fetch_attachment")
            .nth(at)
            .unwrap();
        instance.send(json!({
            "type": "mcp.response", "run_id": 1, "request_id": request["request_id"], "result": result,
        }));
    }
    instance.run_events(1);

    let replies = replies(&setup);
    let folder = setup.run_folder(1);
    let text = |at: usize| replies[at]["content"][0]["text"].as_str().unwrap().to_owned();
    assert!(
        text(0).contains(&folder.join("7-antigo.txt").display().to_string()),
        "{}",
        text(0)
    );
    assert!(
        text(1).contains(&folder.join("8-novo.txt").display().to_string()),
        "{}",
        text(1)
    );
    assert_eq!(replies[2]["isError"], true);
    assert_eq!(text(2), "There is no file with that id");
    assert_eq!(replies[3]["isError"], true, "o servidor não entregou os bytes");
    assert_eq!(
        replies[1]["attachment"],
        Value::Null,
        "o `Agent` não vê o campo do daemon"
    );
    let requested: Vec<i64> = instance
        .shared
        .inbox
        .lock()
        .unwrap()
        .iter()
        .filter(|m| m["type"] == "attachment.request")
        .map(|m| m["attachment_id"].as_i64().unwrap())
        .collect();
    assert_eq!(requested, [7, 8, 10], "o 7 já estava na pasta e não baixa de novo");
    assert!(!folder.exists(), "a pasta some no fim do Run");
}

/// Um repositório git em `roots/<name>` com um origin local fora das raízes, sem tocar em nenhum repositório real.
fn git_repo(setup: &Setup, name: &str) -> PathBuf {
    let git = |dir: &Path, args: &[&str]| {
        let status = Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_AUTHOR_NAME", "t")
            .env("GIT_AUTHOR_EMAIL", "t@t")
            .env("GIT_COMMITTER_NAME", "t")
            .env("GIT_COMMITTER_EMAIL", "t@t")
            .stdout(Stdio::null())
            .status()
            .unwrap();
        assert!(status.success(), "git {args:?}");
    };
    let origin = setup.logs.path().join(format!("{name}-origin.git"));
    let seed = setup.logs.path().join(format!("{name}-seed"));
    let origin_arg = origin.to_str().unwrap();
    git(setup.logs.path(), &["init", "-q", "--bare", "-b", "main", origin_arg]);
    git(setup.logs.path(), &["clone", "-q", origin_arg, seed.to_str().unwrap()]);
    std::fs::create_dir_all(seed.join("a")).unwrap();
    std::fs::create_dir_all(seed.join("b")).unwrap();
    std::fs::write(seed.join("a/a.txt"), "a").unwrap();
    std::fs::write(seed.join("b/b.txt"), "b").unwrap();
    git(&seed, &["add", "-A"]);
    git(&seed, &["commit", "-qm", "c1"]);
    git(&seed, &["push", "-q", "origin", "main"]);
    let repo = setup.roots.path().join(name);
    git(setup.roots.path(), &["clone", "-q", origin_arg, repo.to_str().unwrap()]);
    PathBuf::from(real(&repo))
}

fn for_task(message: Value, task_id: i64) -> Value {
    with(message, "task_id", json!(task_id))
}

fn worktree_of(setup: &Setup, task_id: i64, repository: &str) -> PathBuf {
    PathBuf::from(real(setup.home.path()))
        .join("worktrees")
        .join(task_id.to_string())
        .join(repository)
}

fn started(inbox: &[Value], run_id: i64) -> bool {
    inbox
        .iter()
        .any(|m| m["run_id"] == run_id && m["event"]["kind"] == "started")
}

fn workdirs(events: &[(i64, Value)]) -> Vec<(i64, Value)> {
    events
        .iter()
        .filter(|(_, event)| event["kind"] == "workdir")
        .cloned()
        .collect()
}

#[test]
fn a_task_run_starts_claude_in_the_task_worktree() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 7));
    let events = instance.run_events(1);

    let worktree = worktree_of(&setup, 7, "repo");
    assert_eq!(setup.invocations()[0]["cwd"], json!(worktree));
    assert_eq!(
        events[0],
        (1, json!({ "kind": "workdir", "root": worktree, "stale_base": false }))
    );
    assert_eq!(events[1].1["kind"], "started");
    assert_eq!(workdirs(&events).len(), 1);
    assert_eq!(finished(&events)["result"], "completed");
}

#[test]
fn the_workdir_event_carries_stale_base_when_the_fetch_fails() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let gone = setup.logs.path().join("nao-existe.git");
    let status = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["remote", "set-url", "origin", gone.to_str().unwrap()])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status()
        .unwrap();
    assert!(status.success());
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 7));
    let events = instance.run_events(1);

    let worktree = worktree_of(&setup, 7, "repo");
    assert_eq!(
        events[0],
        (1, json!({ "kind": "workdir", "root": worktree, "stale_base": true }))
    );
    assert_eq!(events[1].1["kind"], "started");
    assert!(worktree.join("a/a.txt").is_file());
    assert_eq!(finished(&events)["result"], "completed");
}

#[test]
fn a_run_in_a_subfolder_of_the_repository_starts_in_the_same_subfolder_of_the_worktree() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo.join("a")), 7));
    instance.run_events(1);

    assert_eq!(
        setup.invocations()[0]["cwd"],
        json!(worktree_of(&setup, 7, "repo").join("a"))
    );
}

#[test]
fn a_root_subfolder_missing_in_the_worktree_rejects_with_worktree_failed() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let local = repo.join("so-local");
    std::fs::create_dir(&local).unwrap();
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    for run_id in [1, 2] {
        instance.send(for_task(run_start(run_id, &local), 7));
        let rejection = instance.rejection(run_id);
        assert_eq!(rejection["reason"], "worktree_failed");
        assert_eq!(
            rejection["detail"],
            "a pasta da raiz não existe na branch `regents/task-7` da Task: traga a pasta para essa branch ou mude a raiz do Agent"
        );
        assert!(instance.events(run_id).is_empty());
    }
    assert!(setup.invocations().is_empty());
    assert!(!worktree_of(&setup, 7, "repo").join("so-local").exists());
}

#[test]
fn a_task_run_on_a_root_without_git_runs_in_the_root() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let root = setup.dir("sem-git");

    instance.send(for_task(run_start(1, &root), 7));
    let events = instance.run_events(1);

    assert_eq!(setup.invocations()[0]["cwd"], json!(real(&root)));
    assert_eq!(
        events[0].1,
        json!({ "kind": "workdir", "root": real(&root), "stale_base": false })
    );
    assert!(!worktree_of(&setup, 7, "sem-git").exists());
}

#[test]
fn a_git_that_cannot_answer_rejects_the_task_run_with_worktree_failed() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    setup.script(
        "git",
        "echo \"fatal: detected dubious ownership in repository at '/x'\" >&2\nexit 128",
    );
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 7));
    let rejection = instance.rejection(1);

    assert_eq!(rejection["reason"], "worktree_failed");
    assert_eq!(
        rejection["detail"],
        "fatal: detected dubious ownership in repository at '/x'"
    );
    assert!(setup.invocations().is_empty());
}

#[test]
fn the_detail_of_a_git_that_cannot_answer_is_cut_at_200_characters() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    setup.script("git", &format!("echo \"fatal: {}\" >&2\nexit 128", "x".repeat(400)));
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 7));
    let rejection = instance.rejection(1);

    assert_eq!(rejection["detail"].as_str().unwrap().chars().count(), 200);
}

#[test]
fn a_run_without_task_id_runs_in_the_root_even_inside_a_git_repository() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &repo));
    let events = instance.run_events(1);

    assert_eq!(setup.invocations()[0]["cwd"], json!(repo));
    assert_eq!(events[0].1["root"], json!(repo));
    assert!(!setup.home.path().join("worktrees/7").exists());
}

fn slow(setup: &Setup) {
    setup.play_lines(&[init("s-1"), json!({ "sleep_ms": 1500 }), success([0, 0, 0, 0])]);
}

#[test]
fn runs_of_different_tasks_on_the_same_root_run_together() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    slow(&setup);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 1));
    instance.send(for_task(run_start(2, &repo), 2));
    instance.wait_until("os dois started", |inbox| started(inbox, 1) && started(inbox, 2));

    let cwds: Vec<Value> = setup.invocations().iter().map(|call| call["cwd"].clone()).collect();
    assert!(cwds.contains(&json!(worktree_of(&setup, 1, "repo"))));
    assert!(cwds.contains(&json!(worktree_of(&setup, 2, "repo"))));
}

#[test]
fn a_second_run_of_the_same_task_on_the_same_root_is_busy() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    slow(&setup);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 1));
    instance.wait_until("o started", |inbox| started(inbox, 1));
    instance.send(for_task(run_start(2, &repo), 1));

    assert_eq!(instance.rejection(2)["reason"], "root_busy");
}

#[test]
fn runs_of_the_same_task_on_sibling_subfolders_run_together() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    slow(&setup);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo.join("a")), 1));
    instance.send(for_task(run_start(2, &repo.join("b")), 1));
    instance.wait_until("os dois started", |inbox| started(inbox, 1) && started(inbox, 2));

    let worktree = worktree_of(&setup, 1, "repo");
    let cwds: Vec<Value> = setup.invocations().iter().map(|call| call["cwd"].clone()).collect();
    assert!(cwds.contains(&json!(worktree.join("a"))) && cwds.contains(&json!(worktree.join("b"))));
    let branches = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args(["worktree", "list", "--porcelain"])
        .output()
        .unwrap();
    let listed = String::from_utf8(branches.stdout).unwrap();
    assert_eq!(listed.matches("branch refs/heads/regents/task-1").count(), 1);
}

#[test]
fn a_chat_run_and_a_task_run_on_the_same_root_run_together() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    slow(&setup);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, &repo));
    instance.send(for_task(run_start(2, &repo), 1));

    instance.wait_until("os dois started", |inbox| started(inbox, 1) && started(inbox, 2));
}

#[test]
fn a_chat_root_that_contains_the_managed_folder_blocks_a_task_run() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    slow(&setup);
    let repo = git_repo(&setup, "repo");
    setup.cli(&["roots", "add", setup.home.path().to_str().unwrap()]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(1, setup.home.path()));
    instance.wait_until("o started", |inbox| started(inbox, 1));
    instance.send(for_task(run_start(2, &repo), 1));

    assert_eq!(instance.rejection(2)["reason"], "root_busy");
    assert!(!worktree_of(&setup, 1, "repo").exists());
}

#[test]
fn a_task_run_outside_the_roots_or_inside_the_managed_folder_is_root_outside() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let outside = git_repo(&setup, "fora");
    setup.cli(&["roots", "remove", setup.roots.path().to_str().unwrap()]);
    setup.cli(&["roots", "add", setup.home.path().to_str().unwrap()]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let managed = PathBuf::from(real(setup.home.path())).join("worktrees");

    instance.send(for_task(run_start(1, &outside), 1));
    instance.send(for_task(run_start(2, &managed), 1));

    assert_eq!(instance.rejection(1)["reason"], "root_outside");
    assert_eq!(instance.rejection(2)["reason"], "root_outside");
    assert!(!managed.join("1").exists());
}

#[test]
fn a_session_root_other_than_the_workdir_is_session_lost_before_any_worktree_exists() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let resumed = |run_id, session_root: &str| {
        let start = for_task(
            with(run_start(run_id, &repo), "native_session_id", json!("sessao-1")),
            1,
        );
        with(start, "session_root", json!(session_root))
    };

    instance.send(resumed(1, repo.to_str().unwrap()));
    assert_eq!(instance.rejection(1)["reason"], "session_lost");
    assert!(!worktree_of(&setup, 1, "repo").exists());
    assert!(setup.invocations().is_empty());

    instance.send(for_task(run_start(2, &repo), 1));
    instance.run_events(2);
    let worktree = worktree_of(&setup, 1, "repo");
    instance.send(resumed(3, &format!("{}/", worktree.display())));
    instance.run_events(3);

    assert_eq!(setup.invocations().len(), 2);
    assert_eq!(setup.invocations()[1]["cwd"], json!(worktree));
}

#[test]
fn a_session_root_of_a_removed_worktree_resumes_when_the_run_makes_it_again() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(for_task(run_start(1, &repo), 1));
    instance.run_events(1);
    let worktree = worktree_of(&setup, 1, "repo");
    std::fs::remove_dir_all(&worktree).unwrap();

    let start = for_task(with(run_start(2, &repo), "native_session_id", json!("sessao-1")), 1);
    instance.send(with(start, "session_root", json!(worktree.to_str().unwrap())));
    instance.run_events(2);

    assert_eq!(setup.invocations().len(), 2);
    assert_eq!(setup.invocations()[1]["cwd"], json!(worktree));
    assert!(worktree.is_dir());
}

#[test]
fn a_session_root_with_a_symlink_or_a_trailing_slash_resumes_a_run_without_task_id() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let root = setup.dir("projeto");
    let link = setup.roots.path().join("atalho");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let resumed = |run_id, session_root: String| {
        with(
            with(run_start(run_id, &root), "native_session_id", json!("sessao-1")),
            "session_root",
            json!(session_root),
        )
    };

    instance.send(resumed(1, format!("{}/", root.display())));
    instance.run_events(1);
    instance.send(resumed(2, link.display().to_string()));
    instance.run_events(2);
    instance.send(resumed(3, setup.dir("outra").display().to_string()));

    assert_eq!(setup.invocations().len(), 2);
    assert_eq!(instance.rejection(3)["reason"], "session_lost");
}

#[test]
fn a_git_failure_rejects_with_worktree_failed_and_a_detail() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let elsewhere = setup.logs.path().join("outro-worktree");
    let status = Command::new("git")
        .arg("-C")
        .arg(&repo)
        .args([
            "worktree",
            "add",
            "-q",
            "-b",
            "regents/task-9",
            elsewhere.to_str().unwrap(),
        ])
        .status()
        .unwrap();
    assert!(status.success());
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 9));
    let rejection = instance.rejection(1);

    assert_eq!(rejection["reason"], "worktree_failed");
    let detail = rejection["detail"].as_str().unwrap();
    assert!(
        detail.starts_with("fatal:") && detail.contains("regents/task-9"),
        "{detail}"
    );
    assert!(detail.chars().count() <= 200);
    assert!(setup.invocations().is_empty());
    assert!(instance.events(1).is_empty());
}

#[test]
fn a_task_id_below_one_rejects_with_worktree_failed() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(for_task(run_start(1, &repo), 0));
    instance.send(for_task(run_start(2, &repo), -3));

    for run_id in [1, 2] {
        let rejection = instance.rejection(run_id);
        assert_eq!(rejection["reason"], "worktree_failed");
        assert_eq!(rejection["detail"], "task_id inválido");
    }
    assert!(setup.invocations().is_empty());
}

fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@t")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@t")
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

/// Roda a `Task` até o fim e devolve o `TaskWorktree` que ficou no disco.
fn run_task(instance: &Instance, setup: &Setup, run_id: i64, repo: &Path, task_id: i64) -> PathBuf {
    instance.send(for_task(run_start(run_id, repo), task_id));
    instance.run_events(run_id);
    worktree_of(setup, task_id, repo.file_name().unwrap().to_str().unwrap())
}

fn removals(inbox: &[Value]) -> Vec<Value> {
    inbox
        .iter()
        .filter(|m| m["type"] == "worktree.removal")
        .cloned()
        .collect()
}

fn request_removal(instance: &Instance, task_id: i64, generation: i64) -> Value {
    let before = removals(&instance.shared.inbox.lock().unwrap()).len();
    instance.send(json!({ "type": "worktree.remove", "task_id": task_id, "generation": generation }));
    let inbox = instance.wait_until("o worktree.removal", |inbox| removals(inbox).len() > before);
    removals(&inbox)[before].clone()
}

#[test]
fn worktree_remove_answers_with_the_kept_worktrees_and_the_generation() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let worktree = run_task(&instance, &setup, 1, &repo, 7);

    let answer = request_removal(&instance, 7, 42);

    assert_eq!(answer["task_id"], 7);
    assert_eq!(answer["generation"], 42);
    assert_eq!(answer["kept"], json!([]));
    assert!(!worktree.exists());
    assert!(git_in(&repo, &["branch", "--list", "regents/task-7"]).contains("regents/task-7"));
    let list = std::fs::read_to_string(setup.home.path().join("worktrees.json")).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&list).unwrap(), json!([]));
}

#[test]
fn two_repositories_of_one_task_report_one_dirty_and_one_unpushed() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let first = git_repo(&setup, "um");
    let second = git_repo(&setup, "dois");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let dirty = run_task(&instance, &setup, 1, &first, 5);
    let unpushed = run_task(&instance, &setup, 2, &second, 5);
    std::fs::write(dirty.join("novo.txt"), "n").unwrap();
    std::fs::write(unpushed.join("w.txt"), "w").unwrap();
    git_in(&unpushed, &["add", "-A"]);
    git_in(&unpushed, &["commit", "-qm", "w"]);

    let answer = request_removal(&instance, 5, 1);

    assert_eq!(
        answer["kept"],
        json!([
            { "repository": "um", "reason": "dirty" },
            { "repository": "dois", "reason": "unpushed" },
        ])
    );
    assert!(dirty.join("novo.txt").is_file() && unpushed.join("w.txt").is_file());
}

#[test]
fn ignored_files_and_a_branch_deleted_on_the_origin_do_not_keep_the_worktree() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    std::fs::write(repo.join(".git/info/exclude"), "node_modules\n").unwrap();
    git_in(&repo, &["config", "fetch.prune", "true"]);
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let worktree = run_task(&instance, &setup, 1, &repo, 3);
    std::fs::create_dir_all(worktree.join("node_modules/x")).unwrap();
    std::fs::write(worktree.join("node_modules/x/i.js"), "i").unwrap();
    std::fs::write(worktree.join("w.txt"), "w").unwrap();
    git_in(&worktree, &["add", "-A"]);
    git_in(&worktree, &["commit", "-qm", "w"]);
    git_in(&worktree, &["push", "-q", "origin", "regents/task-3"]);
    let origin = setup.logs.path().join("repo-origin.git");
    git_in(&origin, &["branch", "-D", "regents/task-3"]);

    let answer = request_removal(&instance, 3, 1);

    assert_eq!(answer["kept"], json!([]));
    assert!(!worktree.exists());
}

#[test]
fn a_worktree_in_use_by_a_live_run_is_busy_and_nothing_is_deleted() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    slow(&setup);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    instance.send(for_task(run_start(1, &repo.join("a")), 2));
    instance.wait_until("o started", |inbox| started(inbox, 1));

    let answer = request_removal(&instance, 2, 1);

    assert_eq!(answer["kept"], json!([{ "repository": "repo", "reason": "busy" }]));
    assert!(worktree_of(&setup, 2, "repo").join("a/a.txt").is_file());
}

#[test]
fn an_unknown_task_has_an_empty_answer_and_two_requests_leave_the_same_state() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let worktree = run_task(&instance, &setup, 1, &repo, 4);
    std::fs::write(worktree.join("novo.txt"), "n").unwrap();

    let unknown = request_removal(&instance, 99, 1);
    let first = request_removal(&instance, 4, 2);
    let second = request_removal(&instance, 4, 3);

    assert_eq!(unknown["kept"], json!([]));
    assert_eq!(first["kept"], json!([{ "repository": "repo", "reason": "dirty" }]));
    assert_eq!(second["kept"], first["kept"]);
    assert!(worktree.join("novo.txt").is_file());
}

#[test]
fn a_task_run_during_the_removal_waits_and_recreates_on_the_same_branch() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play_lines(&[init("s-1"), success([0, 0, 0, 0])]);
    let repo = git_repo(&setup, "repo");
    let _daemon = setup.spawn();
    instance.wait_for_hello();
    let worktree = run_task(&instance, &setup, 1, &repo, 6);
    let marker = setup.logs.path().join("fetching");
    let wrapper = setup.tools.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\ncase \"$*\" in *fetch*) touch {}; sleep 1.5;; esac\nexec /usr/bin/git \"$@\"\n",
            marker.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();

    instance.send(json!({ "type": "worktree.remove", "task_id": 6, "generation": 9 }));
    let deadline = Instant::now() + Duration::from_secs(20);
    while !marker.exists() {
        assert!(Instant::now() < deadline, "o fetch da remoção não começou");
        std::thread::sleep(Duration::from_millis(10));
    }
    instance.send(for_task(run_start(2, &repo), 6));
    let inbox = instance.wait_until("o started do run 2", |inbox| started(inbox, 2));

    let position = |found: &dyn Fn(&Value) -> bool| inbox.iter().position(found).unwrap();
    let removed = position(&|m| m["type"] == "worktree.removal");
    let restarted = position(&|m| m["run_id"] == 2 && m["event"]["kind"] == "started");
    assert!(removed < restarted, "o run esperou a remoção");
    assert_eq!(inbox[removed]["kept"], json!([]));
    assert_eq!(git_in(&worktree, &["branch", "--show-current"]), "regents/task-6");
}
