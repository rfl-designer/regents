use std::time::Duration;

use app::actions::device_grants::{GrantError, create_grant};
use app::actions::members::remove_member;
use app::models::{AutonomyLevel, Device, DeviceGrant, Member, User, Workspace};
use laravel::testing::prelude::*;
use laravel::{db, event};

/// No `refresh_database`: each test runs in one transaction there, and the two writers need their own pool
/// connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

struct Rows {
    workspace: Workspace,
    owner: User,
    user: User,
    target: Member,
    device: Device,
}

async fn rows() -> laravel::Result<Rows> {
    let workspace = Workspace::factory().create().await?;
    let owner = User::factory().create().await?;
    Member::factory()
        .owner()
        .for_(Member::workspace, &workspace)
        .for_(Member::user, &owner)
        .create()
        .await?;
    let user = User::factory().create().await?;
    let target = Member::factory()
        .for_(Member::workspace, &workspace)
        .for_(Member::user, &user)
        .create()
        .await?;
    let device = Device::factory()
        .for_(Device::user, &user)
        .online()
        .with_roots(&["/a"])
        .create()
        .await?;

    Ok(Rows {
        workspace,
        owner,
        user,
        target,
        device,
    })
}

/// A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
async fn checked_then_deleted(
    checked: Result<laravel::Result<()>, tokio::task::JoinError>,
    rows: Rows,
) -> laravel::Result<()> {
    Member::query()
        .filter(Member::workspace_id.eq(rows.workspace.id))
        .delete()
        .await?;
    rows.workspace.delete().await?;
    rows.device.delete().await?;
    rows.owner.delete().await?;
    rows.user.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

async fn active_grants(workspace_id: i64) -> laravel::Result<u64> {
    DeviceGrant::query()
        .filter(DeviceGrant::workspace_id.eq(workspace_id) & DeviceGrant::revoked_at.is_null())
        .count()
        .await
}

#[laravel::test(app = shared_database)]
async fn a_grant_for_a_member_removed_meanwhile_is_refused_after_waiting_for_the_workspace_lock(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let rows = rows().await?;
    let creator = rows.owner.clone();

    let (target, device, workspace_id, target_id) = (
        rows.target.clone(),
        rows.device.clone(),
        rows.workspace.id,
        rows.target.id,
    );
    let checked = laravel::task::spawn(async move {
        let mut concurrent = db::begin().await?;
        db::query!(
            concurrent,
            "SELECT id FROM workspaces WHERE id = {workspace_id} FOR UPDATE"
        )
        .select()
        .await?;
        let now = laravel::now();
        db::query!(
            concurrent,
            "UPDATE members SET removed_at = {now} WHERE id = {target_id}"
        )
        .update()
        .await?;

        let mut creation = laravel::task::spawn(async move {
            create_grant(
                &creator,
                &target,
                &device,
                &["/a/b".to_owned()],
                AutonomyLevel::EditsAllowed,
                true,
                None,
            )
            .await
        });
        let early = tokio::time::timeout(Duration::from_millis(300), &mut creation).await;
        assert!(
            early.is_err(),
            "create_grant should wait for the Workspace lock: {early:?}"
        );

        concurrent.commit().await?;
        let created = creation.await?;
        assert!(matches!(created, Err(GrantError::NotMember)), "{created:?}");
        assert_eq!(active_grants(workspace_id).await?, 0);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, rows).await
}

#[laravel::test(app = shared_database)]
async fn a_removal_and_a_grant_at_once_never_deadlock_and_leave_no_active_grant(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let rows = rows().await?;

    let (owner, target, device, workspace_id) = (
        rows.owner.clone(),
        rows.target.clone(),
        rows.device.clone(),
        rows.workspace.id,
    );
    let checked = laravel::task::spawn(async move {
        // Two parked connections, so neither writer waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Member::query().count(), Member::query().count());
        warm_a?;
        warm_b?;
        let folders = ["/a/b".to_owned()];
        let (removed, created) = tokio::join!(
            remove_member(&owner, &target),
            create_grant(
                &owner,
                &target,
                &device,
                &folders,
                AutonomyLevel::EditsAllowed,
                true,
                None
            )
        );
        assert!(removed.is_ok(), "{removed:?}");
        assert!(matches!(created, Ok(_) | Err(GrantError::NotMember)), "{created:?}");
        assert_eq!(active_grants(workspace_id).await?, 0);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, rows).await
}
