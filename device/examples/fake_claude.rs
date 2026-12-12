//! `claude` falso dos testes. `$FAKE_CLAUDE_SCRIPT` é um NDJSON: cada linha vai ao `stdout`,
//! exceto `{"await":"control_response"}`, `{"sleep_ms":N}`, `{"grandchild_sleep_s":N}` (um `sleep` que o `claude` deixa vivo), `{"stderr":"…"}`, `{"stderr_byte":1}` (um byte que não é UTF-8), `{"exit":N}`
//! e `{"mcp":[…]}`, que inicia o servidor `regents` do `--mcp-config` e troca essas mensagens com ele (o texto
//! `$ADD_DIR` vira a pasta do `--add-dir`).
//! Argumentos, ambiente, `pid` e entrada vão para `$FAKE_CLAUDE_LOG`, e também o que a pasta do `--add-dir` tem ao início.

use serde_json::{Value, json};
use std::fs::OpenOptions;
use std::io::{BufRead, Write};
use std::time::Duration;

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("2.1.0 (Claude Code)");
        return;
    }
    let log_path = std::env::var("FAKE_CLAUDE_LOG").expect("FAKE_CLAUDE_LOG");
    let mut log = OpenOptions::new().create(true).append(true).open(log_path).unwrap();
    // Uma só escrita por linha: dois fakes concorrentes não misturam bytes no mesmo log.
    let mut record = |entry: Value| log.write_all(format!("{entry}\n").as_bytes()).unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap();
    record(json!({ "args": args, "cwd": cwd, "foo": std::env::var("FOO").ok(), "pid": std::process::id() }));
    let mcp_config: Value = args
        .iter()
        .position(|arg| arg == "--mcp-config")
        .and_then(|at| std::fs::read_to_string(&args[at + 1]).ok())
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    let secrets: serde_json::Map<String, Value> = std::env::var("FAKE_CLAUDE_ENV")
        .unwrap_or_default()
        .split(',')
        .filter_map(|name| Some((name.to_owned(), json!(std::env::var(name).ok()?))))
        .collect();
    record(json!({ "mcp_config": mcp_config, "env": secrets }));
    if let Some(dir) = args.iter().position(|arg| arg == "--add-dir").map(|at| &args[at + 1]) {
        let files: serde_json::Map<String, Value> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|entry| {
                let content = std::fs::read(entry.path()).unwrap_or_default();
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    json!(String::from_utf8_lossy(&content)),
                )
            })
            .collect();
        record(json!({ "add_dir": files }));
    }

    let mut stdin = std::io::stdin().lock();
    let mut input = String::new();
    stdin.read_line(&mut input).unwrap();
    record(json!({ "input": serde_json::from_str::<Value>(&input).unwrap_or(Value::Null) }));

    if args.contains(&"--resume".to_owned()) && std::env::var_os("FAKE_CLAUDE_RESUME_FAILS").is_some() {
        eprintln!("No conversation found with session ID: {}", args.last().unwrap());
        std::process::exit(1);
    }

    let script = std::fs::read_to_string(std::env::var("FAKE_CLAUDE_SCRIPT").expect("FAKE_CLAUDE_SCRIPT")).unwrap();
    let mut stdout = std::io::stdout().lock();
    for line in script.lines().filter(|line| !line.trim().is_empty()) {
        let command: Value = serde_json::from_str(line).unwrap_or(Value::Null);
        if command["await"] == "control_response" {
            let mut reply = String::new();
            stdin.read_line(&mut reply).unwrap();
            record(json!({ "control_response": serde_json::from_str::<Value>(&reply).unwrap_or(Value::Null) }));
        } else if let Some(messages) = command["mcp"].as_array() {
            let folder = args
                .iter()
                .position(|arg| arg == "--add-dir")
                .map_or("", |at| args[at + 1].as_str());
            let messages: Vec<Value> = messages
                .iter()
                .map(|message| serde_json::from_str(&message.to_string().replace("$ADD_DIR", folder)).unwrap())
                .collect();
            record(json!({ "mcp_replies": talk(&mcp_config["mcpServers"]["regents"], &messages) }));
        } else if let Some(seconds) = command["grandchild_sleep_s"].as_u64() {
            let child = std::process::Command::new("/bin/sleep")
                .arg(seconds.to_string())
                .spawn()
                .unwrap();
            record(json!({ "grandchild": child.id() }));
            std::mem::forget(child);
        } else if let Some(millis) = command["sleep_ms"].as_u64() {
            std::thread::sleep(Duration::from_millis(millis));
        } else if let Some(text) = command["stderr"].as_str() {
            eprintln!("{text}");
        } else if command["stderr_byte"].is_u64() {
            std::io::stderr().write_all(&[0xff, b'\n']).unwrap();
        } else if let Some(code) = command["exit"].as_i64() {
            std::process::exit(code as i32);
        } else {
            writeln!(stdout, "{line}").unwrap();
            stdout.flush().unwrap();
        }
    }
}

/// Cada mensagem com `id` espera a resposta antes da próxima.
fn talk(server: &Value, messages: &[Value]) -> Vec<Value> {
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    let mut bridge = std::process::Command::new(text(&server["command"]))
        .args(server["args"].as_array().unwrap().iter().map(text))
        .envs(
            server["env"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, value)| (name, text(value))),
        )
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    let mut to_bridge = bridge.stdin.take().unwrap();
    let mut from_bridge = std::io::BufReader::new(bridge.stdout.take().unwrap());
    let mut replies = Vec::new();
    for message in messages {
        writeln!(to_bridge, "{message}").unwrap();
        if message.get("id").is_some() {
            let mut line = String::new();
            from_bridge.read_line(&mut line).unwrap();
            replies.push(serde_json::from_str(&line).unwrap_or(Value::Null));
        }
    }
    drop(to_bridge);
    let _ = bridge.kill();
    let _ = bridge.wait();
    replies
}
