use laravel::prelude::*;

use crate::actions::runs::stop_all;
use crate::http::current_member::CurrentMember;

/// "Parar tudo": stops every `Queued` and `Running` `Run` of the `Agent`, in every `Channel`.
pub async fn destroy(current: CurrentMember, Params((_, agent_id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let agent = current.agent(agent_id).await?;
    stop_all(&agent).await?;

    Ok(Redirect::to(format!(
        "/workspaces/{}/agents/{}",
        current.workspace.id, agent.id
    )))
}
