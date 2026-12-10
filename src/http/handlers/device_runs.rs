use laravel::prelude::*;

use crate::actions::run_tabs::{self, RunsPage};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::agent_runs::RunsQuery;
use crate::http::handlers::devices::own_device;

/// The "Runs" tab of a `Device`: the metadata of every `Run` of the `Device` in this `Workspace`, for its owner only.
pub async fn index(
    current: CurrentMember,
    Params((_, device_id)): Params<(i64, i64)>,
    Query(query): Query<RunsQuery>,
) -> laravel::Result<Json<RunsPage>> {
    let device = own_device(&current, device_id).await?;

    Ok(Json(
        run_tabs::of_device(
            &current.member,
            &device,
            &current.workspace.timezone,
            query.status,
            query.page.unwrap_or(1),
        )
        .await?
        .localized(current.user.language()),
    ))
}
