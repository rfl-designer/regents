//! The `AuditEvent`s of the configuration. Each change calls one of these inside its own `db::transaction`, after its
//! write and its checks, so the event commits or rolls back with the change.

use std::collections::BTreeSet;

use laravel::db::Json;
use laravel::model::create;
use serde_json::{Map, Value};

use crate::models::{AuditAction, AuditEvent, AuditSubject, User};

/// Who made a change: a `User`, or whoever runs the `regents` command on the host.
#[derive(Clone, Copy)]
pub enum Actor<'a> {
    User(&'a User),
    HostCli,
    /// The `User` of the origin `Member` of a `Run` of the `Maestro`, through the `Agent`s of `via` (Spec 4.4).
    OnBehalf {
        user: &'a User,
        via: &'a [String],
    },
}

/// The name that the host CLI signs its `AuditEvent`s with.
pub const HOST_CLI: &str = "CLI do host";

impl<'a> From<&'a User> for Actor<'a> {
    fn from(user: &'a User) -> Self {
        Self::User(user)
    }
}

/// What a change touches: the `Workspace` it belongs to (none for a `Device` no `Workspace` has a grant of), and the
/// name that stays with the row.
pub struct Subject {
    pub workspace_id: Option<i64>,
    pub kind: AuditSubject,
    pub id: i64,
    pub name: String,
}

impl Subject {
    pub fn new(workspace_id: Option<i64>, kind: AuditSubject, id: i64, name: &str) -> Self {
        Self {
            workspace_id,
            kind,
            id,
            name: name.to_owned(),
        }
    }
}

pub async fn created(actor: impl Into<Actor<'_>>, subject: Subject, after: Value) -> laravel::Result<()> {
    record(actor, subject, AuditAction::Created, None, Some(after)).await
}

pub async fn removed(actor: impl Into<Actor<'_>>, subject: Subject, before: Value) -> laravel::Result<()> {
    record(actor, subject, AuditAction::Removed, Some(before), None).await
}

/// Writes only the fields that differ. A save that changed nothing writes nothing.
pub async fn changed(
    actor: impl Into<Actor<'_>>,
    subject: Subject,
    action: AuditAction,
    before: Value,
    after: Value,
) -> laravel::Result<()> {
    match differences(before, after) {
        Some((before, after)) => record(actor, subject, action, Some(before), Some(after)).await,
        None => Ok(()),
    }
}

/// For a change whose value must not be written, such as a credential or a secret value: the `action` says it all.
pub async fn noted(actor: impl Into<Actor<'_>>, subject: Subject, action: AuditAction) -> laravel::Result<()> {
    record(actor, subject, action, None, None).await
}

fn differences(before: Value, after: Value) -> Option<(Value, Value)> {
    let (Value::Object(before), Value::Object(after)) = (&before, &after) else {
        return (before != after).then_some((before, after));
    };
    let mut old_fields = Map::new();
    let mut new_fields = Map::new();
    let keys: BTreeSet<&String> = before.keys().chain(after.keys()).collect();
    for key in keys {
        let old = before.get(key).cloned().unwrap_or(Value::Null);
        let new = after.get(key).cloned().unwrap_or(Value::Null);
        if old != new {
            old_fields.insert(key.clone(), old);
            new_fields.insert(key.clone(), new);
        }
    }

    (!old_fields.is_empty()).then(|| (Value::Object(old_fields), Value::Object(new_fields)))
}

pub async fn record(
    actor: impl Into<Actor<'_>>,
    subject: Subject,
    action: AuditAction,
    before: Option<Value>,
    after: Option<Value>,
) -> laravel::Result<()> {
    let (user_id, user_name, via) = match actor.into() {
        Actor::User(user) => (Some(user.id), user.name.as_str(), None),
        Actor::HostCli => (None, HOST_CLI, None),
        Actor::OnBehalf { user, via } => (Some(user.id), user.name.as_str(), Some(Json(via.to_vec()))),
    };
    create!(AuditEvent {
        workspace_id: subject.workspace_id,
        user_id: user_id,
        user_name: user_name,
        subject_type: subject.kind,
        subject_id: subject.id,
        subject_name: subject.name.as_str(),
        action: action,
        before: before.map(Json),
        after: after.map(Json),
        via: via,
        created_at: laravel::now(),
    })
    .await?;

    Ok(())
}
