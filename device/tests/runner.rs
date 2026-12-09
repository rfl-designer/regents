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

    fn wait_until(&self, what: &str, found: impl Fn(&[Value]) -> bool) -> Vec<Value> {
        let deadline = Instant::now() + Duration::from_secs(20);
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
                    shared.inbox.lock().unwrap().push(message);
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

struct Daemon {
    child: Child,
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
            .env("SHELL", self.tools.path().join("shell"))
            .stderr(Stdio::inherit())
            .spawn()
            .unwrap();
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
        events[0].1,
        json!({ "kind": "started", "native_session_id": "810edc52-3ab2-4545-bdff-852fc658c88c" })
    );
    assert_eq!(
        shape(&events),
        [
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
            "tokens": { "input": 10, "cache_write": 45264, "cache_read": 173675, "output": 2038 },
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
        kinds[1],
        &json!({ "kind": "part.opened", "index": 0, "part": { "type": "text", "text": "" } })
    );
    assert_eq!(kinds[2], &json!({ "kind": "part.delta", "index": 0, "text": "abc" }));
    assert_eq!(kinds[3], &json!({ "kind": "part.delta", "index": 0, "text": "de" }));
    assert_eq!(
        kinds[4],
        &json!({ "kind": "part.closed", "index": 0, "part": { "type": "text", "text": "abcde" } })
    );
    assert_eq!(kinds.len(), 6);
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
        json!([common.as_slice(), extra.as_slice(), mcp.as_slice()].concat())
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
    assert!(inbox.iter().all(|m| m["type"] != "run.event"), "no event: {inbox:?}");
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
        events[0].1,
        json!({ "kind": "started", "native_session_id": "01a2537c-3526-7b20-b10e-ca1ba2809f4c" })
    );
    assert_eq!(
        shape(&events),
        [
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
    assert_eq!(events[0].1["native_session_id"], thread);
    assert_eq!(finished(&events)["result"], "completed");

    setup.play(&recorded("codex", "lost"));
    let start = start_cli(23, "codex", &setup.dir("outro"), "edits_allowed");
    instance.send(with(
        start,
        "native_session_id",
        json!("01a2537c-0000-7000-8000-000000000000"),
    ));
    assert_eq!(instance.rejection(23)["reason"], "session_lost");
    assert!(instance.events(23).is_empty());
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
        events[0].1,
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
        let pids: Vec<i64> = setup
            .log()
            .iter()
            .filter_map(|entry| entry["pid"].as_i64().or(entry["grandchild"].as_i64()))
            .collect();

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
