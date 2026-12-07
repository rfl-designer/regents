//! The catalog of `McpServer`s of a `Workspace`, and what each `Agent` takes from it.

use std::collections::BTreeMap;

use axum::http::Uri;
use laravel::db::{self, Json};
use laravel::model::{create, update};
use serde_json::{Value, json};

use crate::models::{Agent, AgentMcpServer, McpServer, McpTool, ToolRisk, Workspace};
use crate::services::mcp_client;

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("Use letras minúsculas, números e hífen, até 32 caracteres. `regents` é reservado.")]
    InvalidName,
    #[error("Já existe um servidor com este nome.")]
    NameTaken,
    #[error("Use uma URL que começa com https:// ou http://.")]
    InvalidUrl,
    #[error("Com token, use https://. O http:// só serve em localhost.")]
    ClearTextCredential,
    #[error("{0}")]
    Database(laravel::Error),
}

impl From<laravel::Error> for CatalogError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// The name is the namespace of the tools (`name__tool`), so it has no `_`.
fn is_valid_name(name: &str) -> bool {
    (1..=32).contains(&name.len())
        && name != "regents"
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
}

/// shortcut: private network addresses stay open, for self-hosted servers; resolve and filter them when an instance
/// serves `Workspace`s that do not trust each other.
pub fn check_url(url: &str, has_credential: bool) -> Result<(), CatalogError> {
    let uri: Uri = url.parse().map_err(|_| CatalogError::InvalidUrl)?;
    let host = uri
        .host()
        .unwrap_or_default()
        .trim_matches(['[', ']'])
        .to_ascii_lowercase();
    // Link-local is where cloud metadata lives.
    if host.is_empty() || host.starts_with("169.254.") || host.starts_with("fe80:") {
        return Err(CatalogError::InvalidUrl);
    }
    let loopback = host == "localhost" || host == "::1" || host.starts_with("127.");
    match uri.scheme_str() {
        Some("https") => Ok(()),
        Some("http") if !has_credential || loopback => Ok(()),
        Some("http") => Err(CatalogError::ClearTextCredential),
        _ => Err(CatalogError::InvalidUrl),
    }
}

/// Registers the server and reads its tools. A server that does not answer stays in the catalog with the error.
pub async fn add(
    workspace: &Workspace,
    name: &str,
    url: &str,
    credential: Option<&str>,
) -> Result<McpServer, CatalogError> {
    if !is_valid_name(name) {
        return Err(CatalogError::InvalidName);
    }
    check_url(url, credential.is_some())?;

    let created = create!(McpServer {
        workspace_id: workspace.id,
        name: name,
        url: url,
        credential: credential,
    })
    .await;
    let mut server = match created {
        Err(error) if db::is_unique_violation(&error) => return Err(CatalogError::NameTaken),
        result => result?,
    };
    refresh(&mut server).await?;

    Ok(server)
}

/// Reads the tools again. The risks that an `Owner` or `Admin` set stay, and the server cannot loosen a tool by
/// itself. A failure keeps the old tools and records why. Returns whether the server answered.
pub async fn refresh(server: &mut McpServer) -> laravel::Result<bool> {
    let credential = server.credential.as_ref().map(|credential| credential.as_str());
    match mcp_client::list_tools(&server.url, credential).await {
        Ok(listed) => {
            db::transaction(async |_| {
                let mut current = lock(server.id).await?;
                let tools = merge(&listed, &current.tools.0);
                update!(current {
                    tools: Json(tools),
                    last_error: None::<String>,
                    checked_at: laravel::now(),
                })
                .await?;
                *server = current;

                Ok(())
            })
            .await?;

            Ok(true)
        }
        Err(error) => {
            update!(server {
                last_error: error.to_string(),
                checked_at: laravel::now(),
            })
            .await?;

            Ok(false)
        }
    }
}

fn merge(listed: &[Value], known: &[McpTool]) -> Vec<McpTool> {
    let mut tools: Vec<McpTool> = listed.iter().filter_map(|tool| parse(tool, known)).collect();
    let gone: Vec<McpTool> = known
        .iter()
        .filter(|old| !tools.iter().any(|tool| tool.name == old.name))
        .map(|old| McpTool {
            missing: true,
            ..old.clone()
        })
        .collect();
    tools.extend(gone);

    tools
}

/// The hint is the word of the server, so only the first listing of the catalog trusts it: after that, a new tool asks
/// for approval and a known one only gets stricter.
fn parse(tool: &Value, known: &[McpTool]) -> Option<McpTool> {
    let name = tool["name"].as_str().filter(|name| !name.is_empty())?;
    let old = known.iter().find(|old| old.name == name);

    Some(McpTool {
        name: name.to_owned(),
        description: tool["description"].as_str().unwrap_or_default().to_owned(),
        input_schema: match &tool["inputSchema"] {
            Value::Object(schema) => Value::Object(schema.clone()),
            _ => json!({ "type": "object" }),
        },
        read_only: tool["annotations"]["readOnlyHint"] == true && old.map_or(known.is_empty(), |old| old.read_only),
        missing: false,
        risk: old.and_then(|old| old.risk),
    })
}

/// `None` gives the tool back to its `readOnlyHint`.
pub async fn set_risk(server_id: i64, tool: &str, risk: Option<ToolRisk>) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut server = lock(server_id).await?;
        let mut tools = server.tools.0.clone();
        if let Some(found) = tools.iter_mut().find(|known| known.name == tool) {
            found.risk = risk;
            update!(server { tools: Json(tools) }).await?;
        }

        Ok(())
    })
    .await
}

pub struct EnabledServer {
    pub server_id: i64,
    pub restrictions: BTreeMap<String, ToolRisk>,
}

/// Replaces what the `Agent` enables. A server of another `Workspace` is ignored.
pub async fn choose(agent: &Agent, servers: &[EnabledServer], device_mcp: Vec<String>) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut agent = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        update!(agent {
            device_mcp: Json(device_mcp.clone())
        })
        .await?;
        AgentMcpServer::query()
            .filter(AgentMcpServer::agent_id.eq(agent.id))
            .delete()
            .await?;
        for choice in servers {
            let ours = McpServer::query()
                .filter(McpServer::id.eq(choice.server_id) & McpServer::workspace_id.eq(agent.workspace_id))
                .exists()
                .await?;
            if ours {
                create!(AgentMcpServer {
                    agent_id: agent.id,
                    mcp_server_id: choice.server_id,
                    restrictions: Json(choice.restrictions.clone()),
                })
                .await?;
            }
        }

        Ok(())
    })
    .await
}

async fn lock(id: i64) -> laravel::Result<McpServer> {
    McpServer::query()
        .filter(McpServer::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}
