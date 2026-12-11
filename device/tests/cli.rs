use std::fs::OpenOptions;
use std::io::{BufRead, BufReader, Write};
use std::path::PathBuf;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;
use tempfile::TempDir;

fn run(args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .args(args)
        .output()
        .unwrap()
}

fn run_with_state(state: &TempDir, args: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .args(args)
        .env("XDG_STATE_HOME", state.path())
        .output()
        .unwrap()
}

fn log_dir(state: &TempDir) -> PathBuf {
    let dir = state.path().join("regents-device/logs");
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn today_utc() -> String {
    let output = Command::new("date").args(["-u", "+%Y-%m-%d"]).output().unwrap();
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

struct Follower(Child);

impl Drop for Follower {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
fn version_shows_daemon_and_protocol_versions() {
    let output = run(&["--version"]);

    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        format!("regents-device {} (protocolo 2.5)\n", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn unknown_argument_prints_usage_and_exits_with_2() {
    let output = run(&["foo"]);

    assert_eq!(output.status.code(), Some(2));
    let usage = String::from_utf8(output.stderr).unwrap();
    for command in [
        "pair <url>",
        "run",
        "unpair",
        "service",
        "uninstall",
        "status",
        "roots add <pasta>",
        "roots remove <pasta>",
        "roots list",
        "logs [--follow]",
    ] {
        assert!(usage.contains(command), "uso sem `{command}`: {usage}");
    }
}

#[test]
fn no_argument_prints_usage_and_exits_with_2() {
    assert_eq!(run(&[]).status.code(), Some(2));
}

#[test]
fn logs_prints_only_the_newest_log_file() {
    let state = TempDir::new().unwrap();
    let dir = log_dir(&state);
    std::fs::write(
        dir.join(format!("regents-device.{}.log", today_utc())),
        "primeira linha\nsegunda linha\n",
    )
    .unwrap();
    std::fs::write(dir.join("regents-device.1999-01-01.log"), "de outro dia\n").unwrap();

    let output = run_with_state(&state, &["logs"]);

    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(
        String::from_utf8(output.stdout).unwrap(),
        "primeira linha\nsegunda linha\n"
    );
}

#[test]
fn logs_without_todays_file_prints_the_newest_one_and_says_its_day() {
    let state = TempDir::new().unwrap();
    let dir = log_dir(&state);
    std::fs::write(dir.join("regents-device.1999-01-01.log"), "o mais velho\n").unwrap();
    std::fs::write(dir.join("regents-device.1999-01-02.log"), "de ontem\n").unwrap();

    let output = run_with_state(&state, &["logs"]);

    assert_eq!(output.status.code(), Some(0));
    assert_eq!(String::from_utf8(output.stdout).unwrap(), "de ontem\n");
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("1999-01-02"), "{stderr}");
}

#[test]
fn logs_without_any_file_exits_with_1_and_says_so() {
    let state = TempDir::new().unwrap();
    log_dir(&state);

    let output = run_with_state(&state, &["logs"]);

    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8(output.stderr).unwrap();
    assert!(stderr.contains("Nenhum log do daemon"), "{stderr}");
}

#[test]
fn logs_follow_prints_lines_appended_after_start() {
    let state = TempDir::new().unwrap();
    let path = log_dir(&state).join(format!("regents-device.{}.log", today_utc()));
    std::fs::write(&path, "antes\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_regents-device"))
        .args(["logs", "--follow"])
        .env("XDG_STATE_HOME", state.path())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let stdout = child.stdout.take().unwrap();
    let follower = Follower(child);
    let (sent, received) = mpsc::channel();
    thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            if sent.send(line.unwrap()).is_err() {
                break;
            }
        }
    });

    assert_eq!(received.recv_timeout(Duration::from_secs(5)).unwrap(), "antes");
    writeln!(OpenOptions::new().append(true).open(&path).unwrap(), "depois").unwrap();
    assert_eq!(received.recv_timeout(Duration::from_secs(5)).unwrap(), "depois");
    drop(follower);
}
