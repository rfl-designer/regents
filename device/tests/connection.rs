use axum::Router;
use axum::extract::State;
use axum::extract::ws::{Message, WebSocket, WebSocketUpgrade};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use futures_util::{SinkExt, StreamExt};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::io::Read;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tempfile::TempDir;

const TOKEN: &str = "token-secreto-do-device";

enum Script {
    Unauthorized,
    Ws { after_hello: Vec<Value>, close: bool },
}

impl Script {
    fn say(after_hello: Vec<Value>) -> Self {
        Self::Ws {
            after_hello,
            close: false,
        }
    }

    fn say_then_close(after_hello: Vec<Value>) -> Self {
        Self::Ws {
            after_hello,
            close: true,
        }
    }
}

#[derive(Default)]
struct Shared {
    scripts: Mutex<VecDeque<Script>>,
    inbox: Mutex<Vec<(usize, Value)>>,
    authorizations: Mutex<Vec<String>>,
    connections: AtomicUsize,
}

struct Instance {
    url: String,
    shared: Arc<Shared>,
}

impl Instance {
    fn start(scripts: Vec<Script>) -> Self {
        let shared = Arc::new(Shared {
            scripts: Mutex::new(scripts.into()),
            ..Shared::default()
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
        Self { url, shared }
    }

    fn received(&self, kind: &str) -> Vec<(usize, Value)> {
        let inbox = self.shared.inbox.lock().unwrap();
        inbox
            .iter()
            .filter(|(_, message)| message["type"] == kind)
            .cloned()
            .collect()
    }

    fn wait_for(&self, kind: &str, count: usize) -> Vec<(usize, Value)> {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let found = self.received(kind);
            if found.len() >= count {
                return found;
            }
            assert!(
                Instant::now() < deadline,
                "esperava {count} `{kind}`, vieram {}",
                found.len()
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

async fn channel(State(shared): State<Arc<Shared>>, headers: HeaderMap, upgrade: WebSocketUpgrade) -> Response {
    let authorization = headers.get("authorization").and_then(|value| value.to_str().ok());
    shared
        .authorizations
        .lock()
        .unwrap()
        .push(authorization.unwrap_or_default().to_owned());
    let index = shared.connections.fetch_add(1, Ordering::SeqCst);
    let script = shared.scripts.lock().unwrap().pop_front();
    match script.unwrap_or(Script::say(vec![])) {
        Script::Unauthorized => StatusCode::UNAUTHORIZED.into_response(),
        Script::Ws { after_hello, close } => {
            upgrade.on_upgrade(move |socket| serve(shared, index, socket, after_hello, close))
        }
    }
}

async fn serve(shared: Arc<Shared>, index: usize, socket: WebSocket, after_hello: Vec<Value>, close: bool) {
    let (mut tx, mut rx) = socket.split();
    let record = |text: &str| {
        let message: Value = serde_json::from_str(text).unwrap();
        shared.inbox.lock().unwrap().push((index, message));
    };
    if let Some(Ok(Message::Text(text))) = rx.next().await {
        record(&text);
    }
    for message in after_hello {
        tx.send(Message::text(message.to_string())).await.unwrap();
    }
    if close {
        let _ = tx.send(Message::Close(None)).await;
        return;
    }
    while let Some(Ok(message)) = rx.next().await {
        if let Message::Text(text) = message {
            record(&text);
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
    fn exit(&mut self) -> (Option<i32>, String) {
        let deadline = Instant::now() + Duration::from_secs(10);
        let status = loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                break status;
            }
            assert!(Instant::now() < deadline, "o daemon não saiu");
            std::thread::sleep(Duration::from_millis(20));
        };
        let mut stderr = String::new();
        self.child.stderr.take().unwrap().read_to_string(&mut stderr).unwrap();
        (status.code(), stderr)
    }
}

struct Setup {
    home: TempDir,
    state: TempDir,
    tools: TempDir,
    roots: TempDir,
}

impl Setup {
    fn new(instance_url: &str) -> Self {
        let setup = Self {
            home: TempDir::new().unwrap(),
            state: TempDir::new().unwrap(),
            tools: TempDir::new().unwrap(),
            roots: TempDir::new().unwrap(),
        };
        setup.write_config(&json!({
            "instance_url": instance_url,
            "device": { "id": 7, "name": "Mac do Rafa" },
            "roots": [],
        }));
        std::fs::write(setup.home.path().join("token"), TOKEN).unwrap();
        setup.script("claude", "echo '2.1.0 (Claude Code)'");
        setup.script("codex", "echo 'codex-cli 0.172.0'");
        setup.script(
            "shell",
            "printf 'ANTHROPIC_API_KEY=chave\\0OPENAI_API_KEY=chave\\0GEMINI_API_KEY=chave\\0FOO=bar\\0'",
        );
        setup
    }

    fn write_config(&self, config: &Value) {
        std::fs::write(self.home.path().join("config.json"), config.to_string()).unwrap();
    }

    fn script(&self, name: &str, body: &str) {
        let path = self.tools.path().join(name);
        std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn path(&self, name: &str) -> std::path::PathBuf {
        self.home.path().join(name)
    }

    fn spawn(&self) -> Daemon {
        let child = Command::new(env!("CARGO_BIN_EXE_regents-device"))
            .arg("run")
            .env("REGENTS_DEVICE_HOME", self.home.path())
            .env("XDG_STATE_HOME", self.state.path())
            .env("HOME", self.home.path())
            .env("REGENTS_CLAUDE_BIN", self.tools.path().join("claude"))
            .env("REGENTS_CODEX_BIN", self.tools.path().join("codex"))
            .env("REGENTS_AGY_BIN", self.tools.path().join("agy-ausente"))
            .env("SHELL", self.tools.path().join("shell"))
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        Daemon { child }
    }
}

fn real(path: &Path) -> String {
    std::fs::canonicalize(path).unwrap().to_str().unwrap().to_owned()
}

fn welcome() -> Value {
    json!({ "type": "welcome", "device": { "id": 7, "name": "Mac renomeado" }, "runs": [] })
}

fn wait_for_state(setup: &Setup, connected: bool) -> Value {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let state = std::fs::read(setup.path("state.json"))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok());
        if let Some(state) = state.filter(|state| state["connected"] == connected) {
            return state;
        }
        assert!(
            Instant::now() < deadline,
            "state.json não chegou a connected={connected}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn hello_carries_the_token_the_live_roots_and_the_inventory_of_the_three_clis() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance.url);
    let live = setup.roots.path().join("viva");
    std::fs::create_dir(&live).unwrap();
    let link = setup.roots.path().join("atalho");
    std::os::unix::fs::symlink(&live, &link).unwrap();
    setup.write_config(&json!({
        "instance_url": instance.url,
        "roots": [link.to_str().unwrap(), setup.roots.path().join("sumiu").to_str().unwrap()],
    }));
    let _daemon = setup.spawn();

    let hello = &instance.wait_for("hello", 1)[0].1;

    assert_eq!(
        *hello,
        json!({
            "type": "hello",
            "protocol": "2.3",
            "daemon_version": env!("CARGO_PKG_VERSION"),
            "platform": if cfg!(target_os = "macos") { "macos" } else { "linux" },
            "roots": [real(&live)],
        "inventory": {
                "claude": { "installed": true, "version": "2.1.0", "logged_in": true },
                "codex": { "installed": true, "version": "0.172.0", "logged_in": true },
                "agy": { "installed": false, "version": null, "logged_in": true },
            },
            "runs": [],
            "approvals": [],
        })
    );
    assert_eq!(
        *instance.shared.authorizations.lock().unwrap(),
        [format!("Bearer {TOKEN}")]
    );
}

#[test]
fn a_sigterm_leaves_the_state_as_that_of_a_stopped_daemon() {
    let instance = Instance::start(vec![Script::say(vec![welcome()])]);
    let setup = Setup::new(&instance.url);
    let mut daemon = setup.spawn();
    wait_for_state(&setup, true);

    let sent = Command::new("kill")
        .args(["-TERM", &daemon.child.id().to_string()])
        .status()
        .unwrap();
    assert!(sent.success());

    assert_eq!(daemon.exit().0, Some(0));
    wait_for_state(&setup, false);
}

#[test]
fn welcome_saves_the_device_name_and_marks_the_state_connected() {
    let instance = Instance::start(vec![Script::say(vec![welcome()])]);
    let setup = Setup::new(&instance.url);
    let mut daemon = setup.spawn();

    let state = wait_for_state(&setup, true);

    assert_eq!(state["instance_url"], instance.url);
    assert_eq!(state["pid"], daemon.child.id());
    assert_eq!(state["runs"], json!([]));
    assert!(state["since"].is_u64());
    let config: Value = serde_json::from_slice(&std::fs::read(setup.path("config.json")).unwrap()).unwrap();
    assert_eq!(config["device"], json!({ "id": 7, "name": "Mac renomeado" }));
    assert!(daemon.child.try_wait().unwrap().is_none());
}

#[test]
fn ping_gets_a_pong() {
    let instance = Instance::start(vec![Script::say(vec![welcome(), json!({ "type": "ping" })])]);
    let setup = Setup::new(&instance.url);
    let _daemon = setup.spawn();

    let pongs = instance.wait_for("pong", 1);

    assert_eq!(pongs[0].1, json!({ "type": "pong" }));
}

#[test]
fn inventory_refresh_gets_an_inventory() {
    let instance = Instance::start(vec![Script::say(vec![
        welcome(),
        json!({ "type": "inventory.refresh" }),
    ])]);
    let setup = Setup::new(&instance.url);
    let _daemon = setup.spawn();

    let inventories = instance.wait_for("inventory", 1);

    assert_eq!(
        inventories[0].1,
        json!({
            "type": "inventory",
        "inventory": {
                "claude": { "installed": true, "version": "2.1.0", "logged_in": true },
                "codex": { "installed": true, "version": "0.172.0", "logged_in": true },
                "agy": { "installed": false, "version": null, "logged_in": true },
            },
        })
    );
}

#[test]
fn reconnects_and_says_hello_again_after_the_server_closes() {
    let instance = Instance::start(vec![
        Script::say_then_close(vec![welcome()]),
        Script::say(vec![welcome()]),
    ]);
    let setup = Setup::new(&instance.url);
    let _daemon = setup.spawn();

    wait_for_state(&setup, false);
    let hellos = instance.wait_for("hello", 2);

    assert_eq!([hellos[0].0, hellos[1].0], [0, 1]);
    wait_for_state(&setup, true);
}

#[test]
fn revoked_deletes_the_token_and_exits_with_code_1() {
    let instance = Instance::start(vec![Script::say(vec![json!({ "type": "revoked" })])]);
    let setup = Setup::new(&instance.url);
    let mut daemon = setup.spawn();

    let (code, stderr) = daemon.exit();

    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("`Device` revogado."), "{stderr}");
    assert!(!setup.path("token").exists());
}

#[test]
fn a_401_on_open_deletes_the_token_and_exits_with_code_1() {
    let instance = Instance::start(vec![Script::Unauthorized]);
    let setup = Setup::new(&instance.url);
    let mut daemon = setup.spawn();

    let (code, stderr) = daemon.exit();

    assert_eq!(code, Some(1), "{stderr}");
    assert!(stderr.contains("`Device` revogado."), "{stderr}");
    assert!(!setup.path("token").exists());
}

#[test]
fn incompatible_exits_with_code_2_and_names_the_expected_protocol() {
    let instance = Instance::start(vec![Script::say(vec![
        json!({ "type": "incompatible", "expected": "3.0" }),
    ])]);
    let setup = Setup::new(&instance.url);
    let mut daemon = setup.spawn();

    let (code, stderr) = daemon.exit();

    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("Daemon desatualizado: o servidor espera o protocolo 3.0. Atualize o `regents-device`."),
        "{stderr}"
    );
    assert!(setup.path("token").exists());
}

#[test]
fn without_a_token_it_asks_to_pair_and_exits_with_code_1() {
    let instance = Instance::start(vec![]);
    let setup = Setup::new(&instance.url);
    std::fs::remove_file(setup.path("token")).unwrap();
    let mut daemon = setup.spawn();

    let (code, stderr) = daemon.exit();

    assert_eq!(code, Some(1), "{stderr}");
    assert!(
        stderr.contains("Pareie antes com `regents-device pair <url>`."),
        "{stderr}"
    );
    assert_eq!(instance.shared.connections.load(Ordering::SeqCst), 0);
}

#[test]
fn the_log_file_never_holds_the_token() {
    let instance = Instance::start(vec![Script::say(vec![welcome()])]);
    let setup = Setup::new(&instance.url);
    let _daemon = setup.spawn();
    wait_for_state(&setup, true);

    let logs = setup.state.path().join("regents-device/logs");
    let deadline = Instant::now() + Duration::from_secs(10);
    let text = loop {
        let text: String = std::fs::read_dir(&logs)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|file| std::fs::read_to_string(file.path()).ok())
            .collect();
        if text.contains("Mac renomeado") {
            break text;
        }
        assert!(Instant::now() < deadline, "o log não registrou o welcome: {text:?}");
        std::thread::sleep(Duration::from_millis(50));
    };
    assert!(!text.contains(TOKEN));
}
