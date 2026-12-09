use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::runs;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::agent_budgets::UpdateBudget;
use crate::models::{Device, DeviceGrant};

/// The owner of the `Device` sets the `Budget` of the `DeviceGrant`.
pub async fn update(
    current: CurrentMember,
    Params((_, device_id, grant_id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<UpdateBudget>,
) -> laravel::Result<Redirect> {
    let device = Device::query()
        .filter(Device::id.eq(device_id) & Device::user_id.eq(current.user.id))
        .first()
        .await?
        .or_abort(404)?;
    let mut grant = DeviceGrant::query()
        .filter(
            DeviceGrant::id.eq(grant_id)
                & DeviceGrant::device_id.eq(device.id)
                & DeviceGrant::workspace_id.eq(current.workspace.id)
                & DeviceGrant::revoked_at.is_null(),
        )
        .first()
        .await?
        .or_abort(404)?;
    let (budget_tokens, budget_window) = form.stored();
    update!(grant {
        budget_tokens: budget_tokens,
        budget_window: budget_window,
    })
    .await?;
    // A ceiling lowered under the consumption stops the `Queued` `Run`s now.
    runs::dispatch(device.id).await?;

    inertia::flash("notice", "Budget gravado.")?;
    Ok(Redirect::to(format!("/workspaces/{}/devices", current.workspace.id)))
}
