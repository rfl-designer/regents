use laravel::inertia;
use laravel::prelude::*;

use crate::actions::agents::{AgentError, archive_agent};
use crate::http::current_member::CurrentMember;

pub async fn store(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let agent = current.agent(id).await?;
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    match archive_agent(&current.user, &agent).await {
        Ok(()) => {}
        Err(AgentError::Database(error)) => return Err(error),
        Err(refusal) => inertia::flash("error", refusal.to_string())?,
    }

    Ok(Redirect::to(format!(
        "/workspaces/{}/agents/{}",
        current.workspace.id, agent.id
    )))
}
