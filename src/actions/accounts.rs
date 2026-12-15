//! The account of a `User` beyond the password they sign in with: the Tailscale link, and what only the host CLI does.

use laravel::db;
use laravel::model::update;
use laravel::time::Timestamp;
use serde_json::json;

use crate::actions::audit_events::{self, Actor, Subject};
use crate::actions::devices::revoke_device_as;
use crate::events::MembershipChanged;
use crate::models::{AuditAction, AuditSubject, Device, DeviceState, Member, PushSubscription, User};

/// Links the Tailscale login of this connection to the `User`. `false` when another `User` has it.
pub async fn link_tailscale(user: &User, login: &str) -> laravel::Result<bool> {
    let mut user = user.clone();
    // A nested transaction is a savepoint: the refusal leaves the caller's one usable.
    let linked = db::transaction(async |_| update!(user { tailscale_login: login }).await).await;

    match linked {
        Err(error) if db::is_unique_violation(&error) => Ok(false),
        linked => linked.map(|_| true),
    }
}

pub async fn unlink_tailscale(user: &User) -> laravel::Result<()> {
    let mut user = user.clone();

    update!(user {
        tailscale_login: None::<String>
    })
    .await
    .map(|_| ())
}

/// The new hash ends every session of the `User`. A disabled `User` is enabled again; their `Device`s stay `Revoked`.
pub async fn reset_password(user: &User, password: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut user = locked(user.id).await?;
        let was_disabled = user.disabled_at.is_some();
        update!(user {
            password: password,
            disabled_at: None::<Timestamp>,
        })
        .await?;
        for member in memberships(&user).await? {
            audit_events::noted(Actor::HostCli, subject(&member, &user), AuditAction::CredentialChanged).await?;
            record_disabled(&member, &user, was_disabled, false).await?;
        }

        Ok(())
    })
    .await?;

    end_streams(user).await
}

/// Takes away every way in: the password, the sessions, the Tailscale link, the pushes and the `Device`s.
pub async fn disable_user(user: &User) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut user = locked(user.id).await?;
        let was_disabled = user.disabled_at.is_some();
        update!(user {
            password: laravel::str::random(64),
            tailscale_login: None::<String>,
            disabled_at: laravel::now(),
        })
        .await?;
        PushSubscription::query()
            .filter(PushSubscription::user_id.eq(user.id))
            .delete()
            .await?;
        for member in memberships(&user).await? {
            record_disabled(&member, &user, was_disabled, true).await?;
        }

        Ok(())
    })
    .await?;

    let devices = Device::query()
        .filter(Device::user_id.eq(user.id) & Device::state.ne(DeviceState::Revoked))
        .get()
        .await?;
    for device in devices {
        revoke_device_as(Actor::HostCli, &device).await?;
    }

    end_streams(user).await
}

async fn locked(id: i64) -> laravel::Result<User> {
    User::query()
        .filter(User::id.eq(id))
        .lock_for_update()
        .first_or_fail()
        .await
}

async fn memberships(user: &User) -> laravel::Result<Vec<Member>> {
    Member::query()
        .filter(Member::user_id.eq(user.id) & Member::removed_at.is_null())
        .order_by(Member::id)
        .get()
        .await
}

fn subject(member: &Member, user: &User) -> Subject {
    Subject::new(Some(member.workspace_id), AuditSubject::Member, member.id, &user.name)
}

async fn record_disabled(member: &Member, user: &User, before: bool, after: bool) -> laravel::Result<()> {
    audit_events::changed(
        Actor::HostCli,
        subject(member, user),
        AuditAction::Updated,
        json!({ "disabled": before }),
        json!({ "disabled": after }),
    )
    .await
}

/// A stream checks the session only when it opens: closing it sends the tab back through the sign-in.
pub(crate) async fn end_streams(user: &User) -> laravel::Result<()> {
    for member in memberships(user).await? {
        let changed = MembershipChanged {
            workspace_id: member.workspace_id,
            user_id: member.user_id,
        };
        changed.dispatch().await?;
    }

    Ok(())
}
