use std::collections::HashMap;
use std::time::Duration;
use tokio::process::Command;

const DEADLINE: Duration = Duration::from_secs(10);

pub async fn login_env() -> HashMap<String, String> {
    match read_login_shell().await {
        Ok(env) => env,
        Err(reason) => {
            tracing::warn!("não li o ambiente do login shell ({reason}); uso o ambiente do processo");
            std::env::vars().collect()
        }
    }
}

async fn read_login_shell() -> Result<HashMap<String, String>, String> {
    let shell = std::env::var("SHELL")
        .ok()
        .filter(|shell| !shell.is_empty())
        .unwrap_or_else(|| {
            if cfg!(target_os = "macos") {
                "/bin/zsh"
            } else {
                "/bin/bash"
            }
            .to_owned()
        });
    let output = tokio::time::timeout(
        DEADLINE,
        Command::new(shell)
            .args(["-l", "-c", "env -0"])
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .map_err(|_| "passou de 10 s".to_owned())?
    .map_err(|error| error.to_string())?;
    if !output.status.success() {
        return Err(format!("o shell saiu com {}", output.status));
    }
    Ok(output
        .stdout
        .split(|byte| *byte == 0)
        .filter_map(|entry| std::str::from_utf8(entry).ok()?.split_once('='))
        .map(|(name, value)| (name.to_owned(), value.to_owned()))
        .collect())
}
