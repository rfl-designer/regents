//! `claude` falso dos testes. `$FAKE_CLAUDE_SCRIPT` é um NDJSON: cada linha vai ao `stdout`,
//! exceto `{"await":"control_response"}`, `{"sleep_ms":N}`, `{"grandchild_sleep_s":N}` (um `sleep` que o `claude` deixa vivo), `{"stderr":"…"}` e `{"exit":N}`.
//! Argumentos, ambiente, `pid` e entrada vão para `$FAKE_CLAUDE_LOG`.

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
    let mut record = |entry: Value| writeln!(log, "{entry}").unwrap();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cwd = std::env::current_dir().unwrap();
    record(json!({ "args": args, "cwd": cwd, "foo": std::env::var("FOO").ok(), "pid": std::process::id() }));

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
        } else if let Some(code) = command["exit"].as_i64() {
            std::process::exit(code as i32);
        } else {
            writeln!(stdout, "{line}").unwrap();
            stdout.flush().unwrap();
        }
    }
}
