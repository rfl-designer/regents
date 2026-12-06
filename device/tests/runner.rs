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
const DENIAL: &str = "human approval is not available yet";

struct Shared {
    inbox: Mutex<Vec<Value>>,
    outbox: Mutex<Option<UnboundedReceiver<Value>>>,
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
            outbox: Mutex::new(Some(outbox)),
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
    let mut outbox = shared
        .outbox
        .lock()
        .unwrap()
        .take()
        .expect("só a primeira conexão fala");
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
        text.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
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
        .filter(|(_, event)| event["kind"] != "part.delta")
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
fn the_full_fixture_becomes_numbered_events_and_every_permission_is_denied() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("denied"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(5, &setup.dir("projeto")));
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
            "opened tool ToolSearch",
            "closed tool Read failed",
            "closed tool ToolSearch completed",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "opened tool Read",
            "closed tool Read failed",
            "opened reasoning",
            "closed reasoning",
            "opened text",
            "closed text",
            "opened plan",
            "opened tool Agent",
            "opened tool Bash",
            "closed tool Bash failed",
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
    let bash = events
        .iter()
        .map(|(_, event)| event)
        .find(|event| event["kind"] == "part.closed" && event["part"]["name"] == "Bash")
        .unwrap();
    assert_eq!(bash["part"]["output"], DENIAL);
    assert_eq!(
        bash["part"]["input"]["command"]
            .as_str()
            .unwrap()
            .split_whitespace()
            .next(),
        Some("ls")
    );
    let tools_read = events
        .iter()
        .filter(|(_, e)| e["kind"] == "part.opened" && e["part"]["name"] == "Read");
    assert_eq!(tools_read.count(), 2, "as leituras do subagente ficam de fora");

    let responses = control_responses(&setup);
    assert_eq!(responses.len(), 5);
    for response in responses {
        assert_eq!(response["type"], "control_response");
        assert_eq!(response["response"]["subtype"], "success");
        assert!(response["response"]["request_id"].as_str().is_some());
        assert_eq!(
            response["response"]["response"],
            json!({ "behavior": "deny", "message": DENIAL })
        );
    }
}

#[test]
fn a_todo_list_opens_one_plan_and_updates_it_with_the_tool_results_kept() {
    let instance = Instance::start();
    let setup = Setup::new(&instance);
    setup.play(&fixture("plan"));
    let _daemon = setup.spawn();
    instance.wait_for_hello();

    instance.send(run_start(6, &setup.dir("projeto")));
    let events = instance.run_events(6);

    assert_numbered_from_one(&events);
    assert_eq!(
        shape(&events),
        [
            "started",
            "opened reasoning",
            "closed reasoning",
            "opened tool Read",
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
        "--mcp-config",
        "{\"mcpServers\":{}}",
        "--permission-mode",
        "acceptEdits",
        "--permission-prompt-tool",
        "stdio",
        "--disallowedTools",
        "AskUserQuestion",
    ];
    let with_extra = |extra: [&str; 2]| json!([common.as_slice(), extra.as_slice()].concat());
    let invocations = setup.invocations();
    assert_eq!(invocations[0]["args"], with_extra(["--model", "haiku"]));
    assert_eq!(invocations[1]["args"], with_extra(["--resume", "sessao-1"]));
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
fn a_missing_conversation_reruns_without_resume_and_reports_the_new_session() {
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
    let events = instance.run_events(1);

    assert_numbered_from_one(&events);
    assert_eq!(events[0].1["native_session_id"], "huge-0000-0000-0000-000000000000");
    assert_eq!(finished(&events)["result"], "completed");
    let invocations = setup.invocations();
    assert_eq!(invocations.len(), 2);
    assert!(invocations[0]["args"].as_array().unwrap().contains(&json!("--resume")));
    assert!(!invocations[1]["args"].as_array().unwrap().contains(&json!("--resume")));
    let inputs = setup.log().iter().filter(|e| e.get("input").is_some()).count();
    assert_eq!(inputs, 2);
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
