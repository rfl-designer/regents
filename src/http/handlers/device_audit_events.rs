use laravel::prelude::*;

use crate::actions::audit_trail::{self, AuditPage};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::devices::own_device;

#[laravel::query]
pub struct AuditPageQuery {
    pub page: Option<i64>,
}

/// The "Auditoria" tab of a `Device`: its events and those of its grants in this `Workspace`, for its owner only.
pub async fn index(
    current: CurrentMember,
    Params((_, device_id)): Params<(i64, i64)>,
    Query(query): Query<AuditPageQuery>,
) -> laravel::Result<Json<AuditPage>> {
    let device = own_device(&current, device_id).await?;

    Ok(Json(
        audit_trail::device_page(&current.workspace, &current.member, &device, query.page.unwrap_or(1)).await?,
    ))
}
