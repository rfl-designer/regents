//! The reading of the `AuditEvent`s: the "Auditoria" of a `Workspace` for its `Owner` and `Admin`, and the tab of a
//! `Device` for its owner. Both pages hold 50 rows, the newest first, and carry the values as they were written.

use std::collections::HashMap;

use laravel::db;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::Value;

use crate::actions::run_tabs::{PAGE, offset_of};
use crate::models::{AuditAction, AuditEvent, AuditSubject, Device, Workspace};

/// The filters of the "Auditoria": the type, the author's `User` id, and the first and last day as `YYYY-MM-DD`.
#[derive(Default)]
pub struct Filters {
    pub subject: Option<AuditSubject>,
    pub author: Option<i64>,
    pub after: Option<String>,
    pub before: Option<String>,
}

#[derive(Serialize)]
pub struct AuditPage {
    pub rows: Vec<AuditRow>,
    pub has_more: bool,
}

/// An `AuditEvent` as the pages list it: the names are the copies written with it, the values are its `before` and `after`.
#[derive(Serialize)]
pub struct AuditRow {
    pub id: i64,
    pub author: String,
    pub subject_type: AuditSubject,
    pub subject_name: String,
    pub action: AuditAction,
    pub before: Option<Value>,
    pub after: Option<Value>,
    pub created_at: Timestamp,
}

#[derive(Serialize)]
pub struct Author {
    pub id: i64,
    pub name: String,
}

/// The events of the `Workspace` that pass the filters. A day is read in the timezone of the `Workspace`.
pub async fn workspace_page(workspace: &Workspace, filters: &Filters, page: i64) -> laravel::Result<AuditPage> {
    let workspace_id = workspace.id;
    let timezone = workspace.timezone.as_str();
    let subject = filters.subject.map_or("", AuditSubject::as_str);
    let author = filters.author.unwrap_or(0);
    let after = filters.after.as_deref().unwrap_or("");
    let before = filters.before.as_deref().unwrap_or("");
    let (limit, offset) = (PAGE + 1, offset_of(page));
    let found: Vec<(i64,)> = db::query!(
        "SELECT e.id
         FROM audit_events e
         WHERE e.workspace_id = {workspace_id}
           AND ({subject} = '' OR e.subject_type = {subject})
           AND ({author} = 0 OR e.user_id = {author})
           AND ({after} = '' OR CAST(e.created_at AT TIME ZONE 'UTC' AT TIME ZONE {timezone} AS date) >= CAST({after} AS date))
           AND ({before} = '' OR CAST(e.created_at AT TIME ZONE 'UTC' AT TIME ZONE {timezone} AS date) <= CAST({before} AS date))
         ORDER BY e.created_at DESC, e.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64,)>()
    .await?;

    rows(found.into_iter().map(|(id,)| id).collect()).await
}

/// The events of the `Device` that its owner reads in this `Workspace`: the `Device`'s own, the ones written before
/// any `Workspace` had a grant of it, and those of its grants in this `Workspace`.
pub async fn device_page(workspace: &Workspace, device: &Device, page: i64) -> laravel::Result<AuditPage> {
    let (workspace_id, device_id) = (workspace.id, device.id);
    let (device_kind, grant_kind, budget_kind) = (
        AuditSubject::Device.as_str(),
        AuditSubject::DeviceGrant.as_str(),
        AuditSubject::DeviceGrantBudget.as_str(),
    );
    let (limit, offset) = (PAGE + 1, offset_of(page));
    let found: Vec<(i64,)> = db::query!(
        "SELECT e.id
         FROM audit_events e
         WHERE (e.subject_type = {device_kind}
                AND e.subject_id = {device_id}
                AND (e.workspace_id = {workspace_id} OR e.workspace_id IS NULL))
            OR (e.workspace_id = {workspace_id}
                AND e.subject_type IN ({grant_kind}, {budget_kind})
                AND e.subject_id IN (SELECT g.id FROM device_grants g
                                     WHERE g.device_id = {device_id} AND g.workspace_id = {workspace_id}))
         ORDER BY e.created_at DESC, e.id DESC
         LIMIT {limit} OFFSET {offset}"
    )
    .select_as::<(i64,)>()
    .await?;

    rows(found.into_iter().map(|(id,)| id).collect()).await
}

/// The authors of the events of the `Workspace`, for the filter of the "Auditoria".
pub async fn authors(workspace: &Workspace) -> laravel::Result<Vec<Author>> {
    let workspace_id = workspace.id;
    let found: Vec<(i64, String)> = db::query!(
        "SELECT user_id, max(user_name)
         FROM audit_events
         WHERE workspace_id = {workspace_id}
         GROUP BY user_id
         ORDER BY max(user_name)"
    )
    .select_as::<(i64, String)>()
    .await?;

    Ok(found.into_iter().map(|(id, name)| Author { id, name }).collect())
}

/// Builds the page from the ids of its filtered rows, in their order. The extra id only says there is a next page.
async fn rows(mut ids: Vec<i64>) -> laravel::Result<AuditPage> {
    let has_more = ids.len() as i64 > PAGE;
    ids.truncate(PAGE as usize);
    let mut by_id: HashMap<i64, AuditEvent> = AuditEvent::query()
        .filter(AuditEvent::id.is_in(&ids))
        .get()
        .await?
        .into_iter()
        .map(|event| (event.id, event))
        .collect();

    let rows = ids
        .iter()
        .filter_map(|id| by_id.remove(id))
        .map(|event| AuditRow {
            id: event.id,
            author: event.user_name,
            subject_type: event.subject_type,
            subject_name: event.subject_name,
            action: event.action,
            before: event.before.map(|json| json.0),
            after: event.after.map(|json| json.0),
            created_at: event.created_at,
        })
        .collect();

    Ok(AuditPage { rows, has_more })
}
