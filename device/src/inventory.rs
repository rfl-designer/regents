use crate::config::Paths;
use crate::environment::login_env;
use regents_protocol::inventory::{CliInventory, Inventory};
use std::collections::HashMap;
use std::path::Path;
use std::time::Duration;
use tokio::process::Command;

pub async fn collect(paths: &Paths) -> Inventory {
    let env = login_env().await;
    let mcp_servers = paths
        .load()
        .map(|config| config.mcp_servers.into_keys().collect())
        .unwrap_or_default();
    let (claude, codex, agy) = tokio::join!(
        cli("REGENTS_CLAUDE_BIN", "claude", &env, claude_logged_in(&env)),
        cli("REGENTS_CODEX_BIN", "codex", &env, async { codex_logged_in(&env) }),
        cli("REGENTS_AGY_BIN", "agy", &env, agy_logged_in(&env)),
    );
    Inventory {
        claude,
        codex,
        agy,
        mcp_servers,
    }
}

async fn cli(
    variable: &str,
    binary: &str,
    env: &HashMap<String, String>,
    logged_in: impl Future<Output = bool>,
) -> CliInventory {
    let binary = std::env::var(variable).unwrap_or_else(|_| binary.to_owned());
    let (version_text, logged_in) = tokio::join!(version(&binary, env), logged_in);
    CliInventory {
        installed: version_text.is_some(),
        version: version_text.as_deref().and_then(parse_version),
        logged_in,
    }
}

async fn version(binary: &str, env: &HashMap<String, String>) -> Option<String> {
    let output = tokio::time::timeout(
        Duration::from_secs(10),
        Command::new(binary)
            .arg("--version")
            .envs(env)
            .stdin(std::process::Stdio::null())
            .kill_on_drop(true)
            .output(),
    )
    .await
    .ok()?
    .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

pub(crate) fn parse_version(text: &str) -> Option<String> {
    text.split_whitespace()
        .find(|word| {
            let parts: Vec<&str> = word.split('.').collect();
            parts.len() == 3
                && parts
                    .iter()
                    .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()))
        })
        .map(str::to_owned)
}

fn has(env: &HashMap<String, String>, name: &str) -> bool {
    env.get(name).is_some_and(|value| !value.is_empty())
}

fn home_has(env: &HashMap<String, String>, file: &str) -> bool {
    env.get("HOME").is_some_and(|home| Path::new(home).join(file).exists())
}

async fn claude_logged_in(env: &HashMap<String, String>) -> bool {
    if has(env, "ANTHROPIC_API_KEY") || has(env, "CLAUDE_CODE_OAUTH_TOKEN") {
        return true;
    }
    home_has(env, ".claude/.credentials.json") || keychain_has("Claude Code-credentials").await
}

fn codex_logged_in(env: &HashMap<String, String>) -> bool {
    let home = match env.get("CODEX_HOME") {
        Some(home) if !home.is_empty() => Path::new(home).join("auth.json").exists(),
        _ => home_has(env, ".codex/auth.json"),
    };
    home || has(env, "OPENAI_API_KEY") || has(env, "CODEX_API_KEY")
}

/// O `agy` guarda o OAuth do Google no chaveiro (`gemini`) ou em `~/.gemini/oauth_creds.json`.
async fn agy_logged_in(env: &HashMap<String, String>) -> bool {
    has(env, "GEMINI_API_KEY") || home_has(env, ".gemini/oauth_creds.json") || keychain_has("gemini").await
}

async fn keychain_has(service: &str) -> bool {
    if !cfg!(target_os = "macos") {
        return false;
    }
    Command::new("security")
        .args(["find-generic-password", "-s", service])
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .status()
        .await
        .is_ok_and(|status| status.success())
}

#[cfg(test)]
mod tests {
    use super::parse_version;

    #[test]
    fn takes_the_first_n_n_n_word() {
        assert_eq!(parse_version("2.1.0 (Claude Code)").as_deref(), Some("2.1.0"));
        assert_eq!(parse_version("claude v1 10.20.30 e 4.5.6").as_deref(), Some("10.20.30"));
        assert_eq!(parse_version("sem versão 1.2"), None);
    }
}
