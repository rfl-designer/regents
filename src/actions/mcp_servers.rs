//! The catalog of `McpServer`s of a `Workspace`, and what each `Agent` takes from it.

use std::collections::BTreeMap;

use laravel::db::{self, Json};
use laravel::model::{create, update};
use serde_json::{Map, Value, json};

use crate::actions::audit_events::{self, Subject};
use crate::models::{Agent, AgentMcpServer, AuditAction, AuditSubject, McpServer, McpTool, ToolRisk, User, Workspace};
use crate::services::mcp_client::{self, McpError, check_url};

#[derive(Debug, thiserror::Error)]
pub enum CatalogError {
    #[error("Use letras minúsculas, números e hífen, até 32 caracteres. `regents` é reservado.")]
    InvalidName,
    #[error("Já existe um servidor com este nome.")]
    NameTaken,
    #[error("{0}")]
    Url(#[from] McpError),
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

/// Registers the server and reads its tools. A server that does not answer stays in the catalog with the error.
pub async fn add(
    actor: &User,
    workspace: &Workspace,
    name: &str,
    url: &str,
    credential: Option<&str>,
) -> Result<McpServer, CatalogError> {
    if !is_valid_name(name) {
        return Err(CatalogError::InvalidName);
    }
    check_url(url, credential.is_some())?;

    let created = db::transaction(async |_| {
        let server = create!(McpServer {
            workspace_id: workspace.id,
            name: name,
            url: url,
            credential: credential,
        })
        .await?;
        audit_events::created(
            actor,
            Subject::new(
                Some(server.workspace_id),
                AuditSubject::McpServer,
                server.id,
                &server.name,
            ),
            server_fields(&server),
        )
        .await?;

        Ok(server)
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
                let tools = merge(&listed, &current.tools.0, current.listed_at.is_none());
                let listed_at = current.listed_at.unwrap_or_else(|| laravel::now().into());
                update!(current {
                    tools: Json(tools),
                    last_error: None::<String>,
                    checked_at: laravel::now(),
                    listed_at: listed_at,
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

fn merge(listed: &[Value], known: &[McpTool], first: bool) -> Vec<McpTool> {
    let mut tools: Vec<McpTool> = listed.iter().filter_map(|tool| parse(tool, known, first)).collect();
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

/// The hint is the word of the server, so only the first listing that answers trusts it: after that, a new tool asks
/// for approval and a known one only gets stricter.
fn parse(tool: &Value, known: &[McpTool], first: bool) -> Option<McpTool> {
    let name = tool["name"].as_str().filter(|name| !name.is_empty())?;
    let old = known.iter().find(|old| old.name == name);

    Some(McpTool {
        name: name.to_owned(),
        description: tool["description"].as_str().unwrap_or_default().to_owned(),
        input_schema: match &tool["inputSchema"] {
            Value::Object(schema) => Value::Object(schema.clone()),
            _ => json!({ "type": "object" }),
        },
        read_only: tool["annotations"]["readOnlyHint"] == true && old.map_or(first, |old| old.read_only),
        missing: false,
        risk: old.and_then(|old| old.risk),
    })
}

/// The credential of the server is replaced, and its tools are read again. The credential never reaches an `AuditEvent`,
/// and the same credential saved again writes nothing.
pub async fn replace_credential(actor: &User, server: &mut McpServer, credential: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        *server = lock(server.id).await?;
        if server
            .credential
            .as_ref()
            .is_some_and(|known| known.as_str() == credential)
        {
            return Ok(());
        }
        update!(server { credential: credential }).await?;
        audit_events::noted(
            actor,
            Subject::new(
                Some(server.workspace_id),
                AuditSubject::McpServer,
                server.id,
                &server.name,
            ),
            AuditAction::CredentialChanged,
        )
        .await
    })
    .await?;

    refresh(server).await?;

    Ok(())
}

/// Removes the server from the catalog. The `Agent`s that enabled it lose it with their rows.
pub async fn remove(actor: &User, server: &McpServer) -> laravel::Result<()> {
    db::transaction(async |_| {
        let removed = McpServer::query().filter(McpServer::id.eq(server.id)).delete().await?;
        if removed == 0 {
            return Ok(());
        }
        audit_events::removed(
            actor,
            Subject::new(
                Some(server.workspace_id),
                AuditSubject::McpServer,
                server.id,
                &server.name,
            ),
            server_fields(server),
        )
        .await
    })
    .await
}

/// `None` gives the tool back to its `readOnlyHint`.
pub async fn set_risk(actor: &User, server_id: i64, tool: &str, risk: Option<ToolRisk>) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut server = lock(server_id).await?;
        let mut tools = server.tools.0.clone();
        let Some(found) = tools.iter_mut().find(|known| known.name == tool) else {
            return Ok(());
        };
        let previous = found.risk;
        found.risk = risk;
        if previous == risk {
            return Ok(());
        }
        update!(server { tools: Json(tools) }).await?;
        audit_events::record(
            actor,
            Subject::new(
                Some(server.workspace_id),
                AuditSubject::McpServer,
                server.id,
                &server.name,
            ),
            AuditAction::RiskChanged,
            Some(json!({ "tool": tool, "risk": previous })),
            Some(json!({ "tool": tool, "risk": risk })),
        )
        .await
    })
    .await
}

/// The fields of a server that an `AuditEvent` records. Its credential is only known to be set or not.
fn server_fields(server: &McpServer) -> Value {
    json!({ "name": server.name, "url": server.url, "credential": server.credential.is_some() })
}

pub struct EnabledServer {
    pub server_id: i64,
    pub restrictions: BTreeMap<String, ToolRisk>,
}

/// Replaces what the `Agent` enables. A server of another `Workspace` is ignored.
pub async fn choose(
    actor: &User,
    agent: &Agent,
    servers: &[EnabledServer],
    device_mcp: Vec<String>,
) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut agent = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let before = tools_fields(agent.id).await?;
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
        audit_events::changed(
            actor,
            Subject::new(Some(agent.workspace_id), AuditSubject::Agent, agent.id, &agent.name),
            AuditAction::Updated,
            before,
            tools_fields(agent.id).await?,
        )
        .await
    })
    .await
}

/// The servers an `Agent` enables by name, with the risk it gives each tool, and the device servers it enables.
async fn tools_fields(agent_id: i64) -> laravel::Result<Value> {
    let agent = Agent::find_or_fail(agent_id).await?;
    let choices = AgentMcpServer::query()
        .with(AgentMcpServer::mcp_server)
        .filter(AgentMcpServer::agent_id.eq(agent_id))
        .get()
        .await?;
    let mut servers = Map::new();
    for choice in choices {
        servers.insert(
            choice.mcp_server.name.clone(),
            serde_json::to_value(&choice.restrictions.0)?,
        );
    }

    Ok(json!({ "mcp_servers": servers, "device_mcp": agent.device_mcp.0 }))
}

async fn lock(id: i64) -> laravel::Result<McpServer> {
    McpServer::query()
        .filter(McpServer::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}
