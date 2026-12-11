use laravel::db::{self, AnyTransaction};
use laravel::model::update;
use serde_json::{Value, json};

use crate::actions::audit_events::{self, Subject};
use crate::actions::device_grants::revoke_member_grants;
use crate::actions::routines;
use crate::actions::runs::{stop_in_conversations, stop_in_daemons};
use crate::events::MembershipChanged;
use crate::models::{AuditAction, AuditSubject, Member, MemberRole, User, Workspace};

#[derive(Debug, thiserror::Error)]
pub enum MemberError {
    #[error("O Workspace precisa de pelo menos um Owner.")]
    LastOwner,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for MemberError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

pub async fn change_role(actor: &User, target: &Member, role: MemberRole) -> Result<Member, MemberError> {
    let changed = db::transaction(async |tx| {
        if role != MemberRole::Owner && is_last_owner(target).await? {
            return Ok(None);
        }
        let mut target = locked(target.id).await?;
        let before = member_fields(&target);
        update!(target { role: role }).await?;
        audit_events::changed(
            actor,
            member_subject(&target).await?,
            AuditAction::Updated,
            before,
            member_fields(&target),
        )
        .await?;
        membership_changed(tx, &target).await?;

        Ok(Some(target))
    })
    .await?;

    changed.ok_or(MemberError::LastOwner)
}

pub async fn remove_member(actor: &User, target: &Member) -> Result<(), MemberError> {
    let removed = db::transaction(async |tx| {
        if is_last_owner(target).await? {
            return Ok(false);
        }
        let mut target = locked(target.id).await?;
        if target.removed_at.is_some() {
            return Ok(true);
        }
        let before = member_fields(&target);
        update!(target {
            removed_at: laravel::now()
        })
        .await?;
        audit_events::changed(
            actor,
            member_subject(&target).await?,
            AuditAction::Removed,
            before,
            member_fields(&target),
        )
        .await?;
        // The `DirectMessage`s keep their rows: a reactivated `Member` sees them and their `ReadMarker`s again.
        let member_id = target.id;
        db::query!(
            tx,
            "DELETE FROM channel_participants WHERE member_id = {member_id}
             AND channel_id IN (SELECT id FROM channels WHERE kind = 'channel')"
        )
        .delete()
        .await?;
        db::query!(
            tx,
            "DELETE FROM read_markers WHERE member_id = {member_id}
             AND channel_id IN (SELECT id FROM channels WHERE kind = 'channel'
                                OR (kind = 'thread' AND root_channel_id IN (SELECT id FROM channels WHERE kind = 'channel')))"
        )
        .delete()
        .await?;
        routines::pause_orphans(tx, target.workspace_id).await?;
        // Boxed, both: the stop of the `Run`s is deep, and inline this future overflows the 2 MB stack of a worker.
        Box::pin(revoke_member_grants(tx, actor, &target)).await?;
        let directs = db::query!(
            tx,
            "WITH directs AS (
                 SELECT channels.id FROM channels
                 JOIN channel_participants ON channel_participants.channel_id = channels.id
                 WHERE channels.kind = 'direct' AND channels.direct_agent_id IS NOT NULL
                   AND channel_participants.member_id = {member_id})
             SELECT id FROM directs
             UNION SELECT id FROM channels WHERE root_channel_id IN (SELECT id FROM directs)"
        )
        .select_as::<(i64,)>()
        .await?;
        let conversations: Vec<i64> = directs.into_iter().map(|(id,)| id).collect();
        let running = Box::pin(stop_in_conversations(&conversations)).await?;
        stop_in_daemons(tx, &running).await?;
        membership_changed(tx, &target).await?;

        Ok(true)
    })
    .await?;

    if removed { Ok(()) } else { Err(MemberError::LastOwner) }
}

/// Whether `target` is the `Workspace`'s only active `Owner`. The `Workspace` row lock makes
/// concurrent changes count one after the other.
async fn is_last_owner(target: &Member) -> laravel::Result<bool> {
    Workspace::query()
        .filter(Workspace::id.eq(target.workspace_id))
        .lock_for_update()
        .first()
        .await?;
    if Member::find_or_fail(target.id).await?.role != MemberRole::Owner {
        return Ok(false);
    }
    let other_owners = Member::query()
        .filter(
            Member::workspace_id.eq(target.workspace_id)
                & Member::role.eq(MemberRole::Owner)
                & Member::removed_at.is_null()
                & Member::id.ne(target.id),
        )
        .count()
        .await?;

    Ok(other_owners == 0)
}

/// The `Member` as it is now: another request may have changed it since `target` was read.
async fn locked(id: i64) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}

/// The fields of a `Member` that an `AuditEvent` records: its role, and whether it has left.
fn member_fields(member: &Member) -> Value {
    json!({ "role": member.role, "removed": member.removed_at.is_some() })
}

async fn member_subject(member: &Member) -> laravel::Result<Subject> {
    let user = User::find_or_fail(member.user_id).await?;

    Ok(Subject::new(
        Some(member.workspace_id),
        AuditSubject::Member,
        member.id,
        &user.name,
    ))
}

async fn membership_changed(tx: &mut AnyTransaction<'_>, member: &Member) -> laravel::Result<()> {
    let changed = MembershipChanged {
        workspace_id: member.workspace_id,
        user_id: member.user_id,
    };

    tx.after_commit(|| async move { changed.dispatch().await }).await
}
