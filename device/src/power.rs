use std::process::Stdio;
use tokio::process::{Child, Command};

pub fn hold() -> Option<Child> {
    let mut command = if cfg!(target_os = "macos") {
        let mut command = Command::new("caffeinate");
        command.args(["-i", "-w", &std::process::id().to_string()]);
        command
    } else {
        let mut command = Command::new("systemd-inhibit");
        command.args([
            "--what=idle:sleep",
            "--who=regents-device",
            "--why=Run em execução",
            "sleep",
            "infinity",
        ]);
        command
    };
    command
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .kill_on_drop(true);
    match command.spawn() {
        Ok(child) => Some(child),
        Err(error) => {
            tracing::warn!("não consegui segurar o computador acordado: {error}");
            None
        }
    }
}
