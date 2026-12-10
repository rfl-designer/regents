use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::actions::mcp_servers::{self, CatalogError};
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::Locale;
use crate::models::{AgentMcpServer, McpServer};
use crate::services::mcp_client;
use crate::support::i18n::tr;

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let servers = McpServer::query()
        .filter(McpServer::workspace_id.eq(current.workspace.id))
        .order_by(McpServer::name)
        .get()
        .await?;
    let uses = AgentMcpServer::query()
        .with(AgentMcpServer::agent)
        .filter(AgentMcpServer::mcp_server_id.is_in(servers.iter().map(|server| server.id).collect::<Vec<_>>()))
        .order_by(AgentMcpServer::id)
        .get()
        .await?;

    Ok(inertia::render(
        "mcp/Index",
        props! {
            shell => shell_props(&current).await?,
            servers => servers.iter().map(|server| payload(server, &uses, current.user.language())).collect::<Vec<_>>(),
        },
    ))
}

/// The credential is write-only: the page only learns whether there is one.
fn payload(server: &McpServer, uses: &[AgentMcpServer], locale: Locale) -> Value {
    json!({
        "id": server.id,
        "name": server.name,
        "url": server.url,
        "has_credential": server.credential.is_some(),
        "last_error": server.last_error.as_deref().map(|error| tr(locale, error)),
        "checked_at": server.checked_at,
        "agents": uses.iter()
            .filter(|choice| choice.mcp_server_id == server.id)
            .map(|choice| choice.agent.name.clone())
            .collect::<Vec<_>>(),
        "tools": server.offered().map(|tool| json!({
            "name": tool.name,
            "description": tool.description,
            "read_only": tool.read_only,
            "risk": tool.base_risk(),
            "overridden": tool.risk.is_some(),
        })).collect::<Vec<_>>(),
    })
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreMcpServer {
    #[validate(required.message("Dê um nome ao servidor."))]
    pub name: String,
    #[validate(required.message("Informe a URL."), max_length(2_000))]
    pub url: String,
    #[validate(max_length(8_000))]
    pub credential: Option<String>,
}

pub async fn store(current: CurrentMember, Valid(form): Valid<StoreMcpServer>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let credential = form.credential.as_deref().filter(|credential| !credential.is_empty());

    match mcp_servers::add(&current.workspace, &form.name, &form.url, credential).await {
        Ok(_) => Ok(redirect(&current)),
        Err(CatalogError::Database(error)) => Err(error),
        Err(refusal @ CatalogError::Url(_)) => Err(InvalidInput::new().with("url", refusal.to_string()).into()),
        Err(refusal) => Err(InvalidInput::new().with("name", refusal.to_string()).into()),
    }
}

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMcpServer {
    #[validate(required.message("Informe o novo token."), max_length(8_000))]
    pub credential: String,
}

/// Only the credential changes. A new URL is a new server, so a stored credential never goes to another address.
pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateMcpServer>,
) -> laravel::Result<Redirect> {
    let mut server = own(&current, id).await?;
    if let Err(refusal) = mcp_client::check_url(&server.url, true) {
        return Err(InvalidInput::new().with("credential", refusal.to_string()).into());
    }
    update!(server {
        credential: form.credential.as_str()
    })
    .await?;
    mcp_servers::refresh(&mut server).await?;

    Ok(redirect(&current))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let server = own(&current, id).await?;
    McpServer::query().filter(McpServer::id.eq(server.id)).delete().await?;

    Ok(redirect(&current))
}

/// The server of this `Workspace`, for an `Owner` or `Admin`.
pub async fn own(current: &CurrentMember, id: i64) -> laravel::Result<McpServer> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;

    McpServer::query()
        .filter(McpServer::id.eq(id) & McpServer::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)
}

pub fn redirect(current: &CurrentMember) -> Redirect {
    Redirect::to(format!("/workspaces/{}/mcp-servers", current.workspace.id))
}
