use app::actions::members::{MemberError, remove_member};
use app::models::{Member, MemberRole, User, Workspace};
use laravel::event;
use laravel::testing::prelude::*;

/// No `refresh_database`: each test runs in one transaction there, and the two removals need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = shared_database)]
async fn two_owners_removed_at_once_leave_one_owner(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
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

    let (first_owner, second_owner, workspace_id) = (owners[0].clone(), owners[1].clone(), workspace.id);
    // A spawned task turns a failed assertion into an error here, so the rows below are deleted anyway.
    let checked = laravel::task::spawn(async move {
        let (first, second) = tokio::join!(remove_member(&first_owner), remove_member(&second_owner));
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
