use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::models::{Channel, ChannelParticipant, ConversationKind, Member, User, Workspace};
use laravel::testing::prelude::*;

/// No `refresh_database`: each test runs in one transaction there, and the two openings need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = shared_database)]
async fn two_simultaneous_openings_create_one_direct_message(_app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let users = User::factory().count(2).create().await?;
    let mut members = Vec::new();
    for user in &users {
        members.push(
            Member::factory()
                .for_(Member::workspace, &workspace)
                .for_(Member::user, user)
                .create()
                .await?,
        );
    }

    let (first, second, workspace_id) = (members[0].clone(), members[1].clone(), workspace.id);
    let checked = laravel::task::spawn(async move {
        // Two parked connections, so neither opening waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Member::query().count(), Member::query().count());
        warm_a?;
        warm_b?;
        let (from_first, from_second) = tokio::join!(
            open_direct_message(&first, DirectTarget::Member(second.clone())),
            open_direct_message(&second, DirectTarget::Member(first.clone())),
        );
        let (from_first, from_second) = (from_first?, from_second?);
        assert_eq!(from_first.id, from_second.id);
        let rows = Channel::query()
            .filter(Channel::workspace_id.eq(workspace_id) & Channel::kind.eq(ConversationKind::Direct))
            .count()
            .await?;
        let participants = ChannelParticipant::query()
            .filter(ChannelParticipant::channel_id.eq(from_first.id))
            .count()
            .await?;
        assert_eq!((rows, participants), (1, 2));

        laravel::Result::Ok(())
    })
    .await;

    Channel::query()
        .filter(Channel::workspace_id.eq(workspace.id))
        .delete()
        .await?;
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
