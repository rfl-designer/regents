use axum::extract::State;
use axum::http::{HeaderMap, StatusCode};
use axum::routing::{delete, post};
use axum::{Json, Router};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::TcpListener;
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Command, Output};
use std::sync::{Arc, Mutex};
use tempfile::TempDir;

struct Instance {
    url: String,
    shared: Arc<Shared>,
}

struct Shared {
    polls: Mutex<VecDeque<(u16, Value)>>,
    started: Mutex<Vec<Value>>,
    authorizations: Mutex<Vec<String>>,
    delete_status: u16,
    calls: Mutex<usize>,
}

impl Instance {
    fn start(polls: Vec<(u16, Value)>, delete_status: u16) -> Self {
        let shared = Arc::new(Shared {
            polls: Mutex::new(polls.into()),
            started: Mutex::default(),
            authorizations: Mutex::default(),
            delete_status,
            calls: Mutex::default(),
        });
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let app = Router::new()
            .route("/api/device/pairings", post(start_pairing))
            .route("/api/device/pairings/token", post(poll_token))
            .route("/api/device", delete(revoke))
            .with_state(shared.clone());
        std::thread::spawn(move || {
            tokio::runtime::Runtime::new().unwrap().block_on(async {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                axum::serve(listener, app).await.unwrap();
            });
        });
        Self { url, shared }
    }

    fn calls(&self) -> usize {
        *self.shared.calls.lock().unwrap()
    }
}

async fn start_pairing(State(shared): State<Arc<Shared>>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    *shared.calls.lock().unwrap() += 1;
    shared.started.lock().unwrap().push(body);
    (
        StatusCode::CREATED,
        Json(json!({
            "device_code": "dev-code",
            "user_code": "ABCD-2345",
            "approval_url": "https://regents.test/devices/approve",
            "interval": 0,
            "expires_in": 600,
        })),
    )
}

async fn poll_token(State(shared): State<Arc<Shared>>, Json(body): Json<Value>) -> (StatusCode, Json<Value>) {
    *shared.calls.lock().unwrap() += 1;
    assert_eq!(body, json!({ "device_code": "dev-code" }));
    let (status, body) = shared.polls.lock().unwrap().pop_front().unwrap_or((404, json!({})));
    (StatusCode::from_u16(status).unwrap(), Json(body))
}

async fn revoke(State(shared): State<Arc<Shared>>, headers: HeaderMap) -> StatusCode {
    *shared.calls.lock().unwrap() += 1;
    let authorization = headers.get("authorization").unwrap().to_str().unwrap();
    shared.authorizations.lock().unwrap().push(authorization.to_owned());
    StatusCode::from_u16(shared.delete_status).unwrap()
}

fn pending() -> (u16, Value) {
    (200, json!({ "status": "pending" }))
}

fn approved() -> (u16, Value) {
    (
        200,
        json!({
            "status": "approved",
            "token": "tok-123",
            "approved_by": "Ana",
            "device": { "id": 7, "name": "Mac da Ana" },
        }),
    )
}

fn device(home: &TempDir, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .args(args)
        .env("REGENTS_DEVICE_HOME", home.path())
        .output()
        .unwrap()
}

fn stdout(output: &Output) -> String {
    String::from_utf8(output.stdout.clone()).unwrap()
}

fn stderr(output: &Output) -> String {
    String::from_utf8(output.stderr.clone()).unwrap()
}

fn config(home: &TempDir) -> Value {
    serde_json::from_slice(&std::fs::read(home.path().join("config.json")).unwrap()).unwrap()
}

fn mode(path: &Path) -> u32 {
    std::fs::metadata(path).unwrap().permissions().mode() & 0o777
}

fn pair_with(home: &TempDir, instance: &Instance) -> Output {
    device(home, &["pair", &instance.url])
}

#[test]
fn pair_saves_token_and_device_after_approval_and_status_shows_them() {
    let home = TempDir::new().unwrap();
    let instance = Instance::start(vec![pending(), approved()], 204);

    let output = pair_with(&home, &instance);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    let text = stdout(&output);
    assert!(text.contains("Código: ABCD-2345"), "{text}");
    assert!(
        text.contains("Abra https://regents.test/devices/approve e confira o código."),
        "{text}"
    );
    assert!(text.contains("Aprovado por Ana"), "{text}");

    let token = home.path().join("token");
    assert_eq!(std::fs::read_to_string(&token).unwrap(), "tok-123");
    assert_eq!(mode(&token), 0o600);
    assert_eq!(mode(home.path()), 0o700);
    assert_eq!(
        config(&home),
        json!({ "instance_url": instance.url, "device": { "id": 7, "name": "Mac da Ana" }, "roots": [] })
    );

    let started = instance.shared.started.lock().unwrap()[0].clone();
    assert_eq!(started["platform"], std::env::consts::OS);
    assert_eq!(started["daemon_version"], env!("CARGO_PKG_VERSION"));
    assert!(!started["hostname"].as_str().unwrap().is_empty());

    let status = device(&home, &["status"]);
    assert_eq!(status.status.code(), Some(0));
    let text = stdout(&status);
    assert!(text.contains("Mac da Ana (#7)"), "{text}");
    assert!(text.contains(&instance.url), "{text}");
}

#[test]
fn pair_with_token_present_exits_1_without_calling_the_server() {
    let home = TempDir::new().unwrap();
    let instance = Instance::start(vec![approved()], 204);
    assert_eq!(pair_with(&home, &instance).status.code(), Some(0));
    let calls = instance.calls();

    let output = pair_with(&home, &instance);

    assert_eq!(output.status.code(), Some(1));
    assert!(
        stderr(&output).contains(&format!(
            "Este daemon já está pareado com {}. Rode `regents-device unpair` antes.",
            instance.url
        )),
        "{}",
        stderr(&output)
    );
    assert_eq!(instance.calls(), calls);
}

#[test]
fn pair_expired_exits_1_and_saves_no_token() {
    let home = TempDir::new().unwrap();
    let instance = Instance::start(vec![pending(), (200, json!({ "status": "expired" }))], 204);

    let output = pair_with(&home, &instance);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("Pareamento perdido. Rode `regents-device pair` de novo."));
    assert!(!home.path().join("token").exists());
}

#[test]
fn pair_unknown_device_code_exits_1_and_saves_no_token() {
    let home = TempDir::new().unwrap();
    let instance = Instance::start(vec![(404, json!({}))], 204);

    let output = pair_with(&home, &instance);

    assert_eq!(output.status.code(), Some(1));
    assert!(stderr(&output).contains("Pareamento perdido."));
    assert!(!home.path().join("token").exists());
}

#[test]
fn unpair_revokes_with_the_token_and_clears_device_but_keeps_roots() {
    for delete_status in [204, 401] {
        let home = TempDir::new().unwrap();
        let instance = Instance::start(vec![approved()], delete_status);
        assert_eq!(pair_with(&home, &instance).status.code(), Some(0));
        let folder = TempDir::new().unwrap();
        assert_eq!(
            device(&home, &["roots", "add", folder.path().to_str().unwrap()])
                .status
                .code(),
            Some(0)
        );

        let output = device(&home, &["unpair"]);

        assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
        assert!(stdout(&output).contains("`Device` revogado."));
        assert!(!home.path().join("token").exists());
        assert_eq!(*instance.shared.authorizations.lock().unwrap(), ["Bearer tok-123"]);
        let config = config(&home);
        assert_eq!(config["device"], Value::Null);
        assert_eq!(config["roots"].as_array().unwrap().len(), 1);
        assert!(stdout(&device(&home, &["status"])).contains("não pareado"));
    }
}

#[test]
fn unpair_without_server_deletes_the_token_and_warns() {
    let home = TempDir::new().unwrap();
    let instance = Instance::start(vec![approved()], 204);
    assert_eq!(pair_with(&home, &instance).status.code(), Some(0));
    let dead_url = {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", listener.local_addr().unwrap())
    };
    let mut config = config(&home);
    config["instance_url"] = json!(dead_url);
    std::fs::write(home.path().join("config.json"), config.to_string()).unwrap();

    let output = device(&home, &["unpair"]);

    assert_eq!(output.status.code(), Some(0), "{}", stderr(&output));
    assert!(
        stdout(&output).contains(&format!(
            "Sem conexão com {dead_url}. O `Device` continua na lista do dono até a revogação em Meus `Device`s."
        )),
        "{}",
        stdout(&output)
    );
    assert!(!home.path().join("token").exists());
}

#[test]
fn unpair_keeps_the_token_when_the_server_fails() {
    let home = TempDir::new().unwrap();
    let instance = Instance::start(vec![approved()], 500);
    assert_eq!(pair_with(&home, &instance).status.code(), Some(0));

    let output = device(&home, &["unpair"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(home.path().join("token").exists());
}

#[test]
fn status_without_run_says_run_is_not_running() {
    let home = TempDir::new().unwrap();

    let output = device(&home, &["status"]);

    assert_eq!(output.status.code(), Some(0));
    let text = stdout(&output);
    assert!(text.contains("Device: não pareado"), "{text}");
    assert!(
        text.contains("O daemon não está em execução. Rode `regents-device service`."),
        "{text}"
    );
}

#[test]
fn status_with_live_pid_shows_connection_and_runs() {
    let home = TempDir::new().unwrap();
    let state = json!({
        "pid": std::process::id(),
        "instance_url": "https://regents.test",
        "connected": true,
        "since": "2026-12-05T10:00:00Z",
        "runs": [
            { "id": 12, "root": "/Users/rafa/regents", "since": 1_765_000_000 },
            { "id": 15, "root": "/Users/rafa/outro", "since": 1_765_000_100 },
        ],
    });
    std::fs::write(home.path().join("state.json"), state.to_string()).unwrap();

    let text = stdout(&device(&home, &["status"]));

    assert!(text.contains("Conexão: conectado"), "{text}");
    assert!(text.contains("Run #12 em /Users/rafa/regents, há "), "{text}");
    assert!(text.contains("Run #15 em /Users/rafa/outro, há "), "{text}");
    assert!(!text.contains("não está em execução"), "{text}");
}
