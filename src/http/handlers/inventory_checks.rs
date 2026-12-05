use std::time::Duration;

use laravel::prelude::*;
use serde_json::json;

use crate::http::current_member::CurrentMember;
use crate::models::Device;
use crate::services::device_hub::DeviceHub;

const ANSWER_TIMEOUT: Duration = Duration::from_secs(5);

/// "Verificar de novo": asks the daemon for a fresh inventory. Without an answer, it returns the last recorded one.
pub async fn store(current: CurrentMember, Params((_, grant_id)): Params<(i64, i64)>) -> laravel::Result<Response> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let grant = current.active_grant(grant_id).await?;
    let hub = laravel::resolve::<DeviceHub>().await?;

    let answer = hub.refresh_inventory(grant.device_id, ANSWER_TIMEOUT).await;
    let inventory = match &answer {
        Some(inventory) => Some(inventory.clone()),
        None => Device::find_or_fail(grant.device_id)
            .await?
            .inventory
            .map(|inventory| inventory.0),
    };

    Ok(Json(json!({ "inventory": inventory, "answered": answer.is_some() })).into_response())
}
