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
    let version_text = claude_version(&env).await;
    Inventory {
        mcp_servers,
        claude: CliInventory {
            installed: version_text.is_some(),
            version: version_text.as_deref().and_then(parse_version),
            logged_in: logged_in(&env).await,
        },
    }
}

async fn claude_version(env: &HashMap<String, String>) -> Option<String> {
    let binary = std::env::var("REGENTS_CLAUDE_BIN").unwrap_or_else(|_| "claude".to_owned());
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

async fn logged_in(env: &HashMap<String, String>) -> bool {
    let has = |name: &str| env.get(name).is_some_and(|value| !value.is_empty());
    if has("ANTHROPIC_API_KEY") || has("CLAUDE_CODE_OAUTH_TOKEN") {
        return true;
    }
    let credentials_file = env
        .get("HOME")
        .is_some_and(|home| Path::new(home).join(".claude/.credentials.json").exists());
    credentials_file || (cfg!(target_os = "macos") && keychain_has_credentials().await)
}

async fn keychain_has_credentials() -> bool {
    Command::new("security")
        .args(["find-generic-password", "-s", "Claude Code-credentials"])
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
