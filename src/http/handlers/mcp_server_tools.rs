use laravel::prelude::*;

use crate::actions::mcp_servers::set_risk;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::mcp_servers::{own, redirect};
use crate::models::ToolRisk;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateTool {
    pub tool: String,
    /// Empty gives the tool back to its `readOnlyHint`.
    pub risk: Option<ToolRisk>,
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateTool>,
) -> laravel::Result<Redirect> {
    let server = own(&current, id).await?;
    set_risk(&current.user, server.id, &form.tool, form.risk).await?;

    Ok(redirect(&current))
}
