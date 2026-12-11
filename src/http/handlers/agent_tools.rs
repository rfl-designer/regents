use laravel::prelude::*;

use crate::actions::mcp_servers::{EnabledServer, choose};
use crate::http::current_member::CurrentMember;
use crate::models::ToolRisk;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateAgentTools {
    pub servers: Vec<ServerChoice>,
    pub device_mcp: Vec<String>,
}

#[laravel::input]
pub struct ServerChoice {
    pub id: i64,
    pub restrictions: Vec<Restriction>,
}

#[laravel::input]
pub struct Restriction {
    pub tool: String,
    pub risk: ToolRisk,
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateAgentTools>,
) -> laravel::Result<Redirect> {
    let agent = current.agent(id).await?;
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let servers: Vec<EnabledServer> = form
        .servers
        .into_iter()
        .map(|choice| EnabledServer {
            server_id: choice.id,
            restrictions: choice
                .restrictions
                .into_iter()
                .map(|restriction| (restriction.tool, restriction.risk))
                .collect(),
        })
        .collect();
    choose(&current.user, &agent, &servers, form.device_mcp).await?;

    Ok(Redirect::to(format!(
        "/workspaces/{}/agents/{}",
        current.workspace.id, agent.id
    )))
}
