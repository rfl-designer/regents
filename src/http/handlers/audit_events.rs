use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use serde_json::json;

use crate::actions::audit_trail::{self, Filters};
use crate::actions::search::date;
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::AuditSubject;

#[laravel::query]
pub struct AuditQuery {
    pub subject: Option<AuditSubject>,
    pub author: Option<i64>,
    pub after: Option<String>,
    pub before: Option<String>,
    pub page: Option<i64>,
}

/// The "Auditoria" of the `Workspace`: its `AuditEvent`s for the `Owner` and the `Admin`, 50 a page, with the filters.
pub async fn index(current: CurrentMember, Query(query): Query<AuditQuery>) -> laravel::Result<Page> {
    laravel::abort_unless(current.member.can_read_audit(), 403)?;
    let page = query.page.unwrap_or(1);
    let filters = Filters {
        subject: query.subject,
        author: query.author,
        after: query.after.as_deref().and_then(date),
        before: query.before.as_deref().and_then(date),
    };
    let audit = audit_trail::workspace_page(&current.workspace, &current.member, &filters, page)
        .await?
        .localized(current.user.language());

    Ok(inertia::render(
        "audit/Index",
        props! {
            shell => shell_props(&current).await?,
            audit => audit,
            authors => audit_trail::authors(&current.workspace).await?,
            filters => json!({
                "subject": filters.subject,
                "author": filters.author,
                "after": filters.after,
                "before": filters.before,
            }),
            page => page,
        },
    ))
}
