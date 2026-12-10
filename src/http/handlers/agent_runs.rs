use laravel::prelude::*;

use crate::actions::run_tabs::{self, RunsPage};
use crate::actions::runs::stop_all;
use crate::http::current_member::CurrentMember;
use crate::models::RunStatus;

#[laravel::query]
pub struct RunsQuery {
    pub status: Option<RunStatus>,
    pub page: Option<i64>,
}

/// The "Runs" tab of an `Agent`: the `Run`s in the conversations the `Member` reads now.
pub async fn index(
    current: CurrentMember,
    Params((_, agent_id)): Params<(i64, i64)>,
    Query(query): Query<RunsQuery>,
) -> laravel::Result<Json<RunsPage>> {
    let agent = current.agent(agent_id).await?;

    Ok(Json(
        run_tabs::of_agent(
            &current.member,
            &agent,
            &current.workspace.timezone,
            query.status,
            query.page.unwrap_or(1),
        )
        .await?
        .localized(current.user.language()),
    ))
}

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
