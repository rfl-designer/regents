use std::time::Duration;

use app::actions::members::{MemberError, remove_member};
use app::models::{Member, MemberRole, User, Workspace};
use laravel::testing::prelude::*;
use laravel::{db, event};

/// No `refresh_database`: each test runs in one transaction there, and the two removals need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

async fn workspace_with_two_owners() -> laravel::Result<(Workspace, Vec<User>, Vec<Member>)> {
    let workspace = Workspace::factory().create().await?;
    let users = User::factory().count(2).create().await?;
    let mut owners = Vec::new();
    for user in &users {
        owners.push(
            Member::factory()
                .owner()
                .for_(Member::workspace, &workspace)
                .for_(Member::user, user)
                .create()
                .await?,
        );
    }

    Ok((workspace, users, owners))
}

/// A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
async fn checked_then_deleted(
    checked: Result<laravel::Result<()>, tokio::task::JoinError>,
    workspace: Workspace,
    users: Vec<User>,
) -> laravel::Result<()> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id))
        .delete()
        .await?;
    workspace.delete().await?;
    for user in users {
        user.delete().await?;
    }

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

#[laravel::test(app = shared_database)]
async fn two_owners_removed_at_once_leave_one_owner(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let (workspace, users, owners) = workspace_with_two_owners().await?;

    let (first_owner, second_owner, workspace_id) = (owners[0].clone(), owners[1].clone(), workspace.id);
    let (first_user, second_user) = (users[0].clone(), users[1].clone());
    let checked = laravel::task::spawn(async move {
        // Two parked connections, so neither removal waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Member::query().count(), Member::query().count());
        warm_a?;
        warm_b?;
        let (first, second) = tokio::join!(
            remove_member(&second_user, &first_owner),
            remove_member(&first_user, &second_owner)
        );
        let active_owners = Member::query()
            .filter(
                Member::workspace_id.eq(workspace_id)
                    & Member::role.eq(MemberRole::Owner)
                    & Member::removed_at.is_null(),
            )
            .count()
            .await?;
        assert_eq!(active_owners, 1);
        assert!(
            matches!(
                (&first, &second),
                (Ok(()), Err(MemberError::LastOwner)) | (Err(MemberError::LastOwner), Ok(()))
            ),
            "one removal should succeed and the other refuse: {first:?}, {second:?}"
        );

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, workspace, users).await
}

#[laravel::test(app = shared_database)]
async fn removal_waits_for_a_concurrent_owner_removal_to_commit(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let (workspace, users, owners) = workspace_with_two_owners().await?;
    let removal_actor = users[1].clone();

    let (first_owner, second_id, workspace_id) = (owners[0].clone(), owners[1].id, workspace.id);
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
            "UPDATE members SET removed_at = {now} WHERE id = {second_id}"
        )
        .update()
        .await?;

        let mut removal = laravel::task::spawn(async move { remove_member(&removal_actor, &first_owner).await });
        let early = tokio::time::timeout(Duration::from_millis(300), &mut removal).await;
        assert!(
            early.is_err(),
            "remove_member should wait for the Workspace lock: {early:?}"
        );

        concurrent.commit().await?;
        let removed = removal.await?;
        assert!(matches!(removed, Err(MemberError::LastOwner)), "{removed:?}");

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, workspace, users).await
}
