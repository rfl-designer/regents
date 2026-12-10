use app::actions::channels::join_channel;
use app::actions::messages::{PublishTarget, publish_message};
use app::models::{Channel, ConversationKind, Member, Message, User, Workspace};
use laravel::db;
use laravel::testing::prelude::*;

/// No `refresh_database`: each test runs in one transaction there, and the two replies need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

#[laravel::test(app = shared_database)]
async fn two_simultaneous_first_replies_create_one_thread(_app: Application) -> laravel::Result<()> {
    let workspace = Workspace::factory().create().await?;
    let users = User::factory().count(2).create().await?;
    let mut members = Vec::new();
    for user in &users {
        let member = Member::factory()
            .for_(Member::workspace, &workspace)
            .for_(Member::user, user)
            .create()
            .await?;
        members.push(member);
    }
    let root = Channel::factory().for_(Channel::workspace, &workspace).create().await?;
    for member in &members {
        db::transaction(async |tx| join_channel(tx, member, &root).await).await?;
    }
    let parent = Message::factory()
        .for_(Message::channel, &root)
        .for_(Message::member, &members[0])
        .create()
        .await?;

    let (first, second, root_id, parent_id) = (members[0].clone(), members[1].clone(), root.id, parent.id);
    let checked = laravel::task::spawn(async move {
        let (root, parent) = (
            Channel::find_or_fail(root_id).await?,
            Message::find_or_fail(parent_id).await?,
        );
        // Two parked connections, so neither reply waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Member::query().count(), Member::query().count());
        warm_a?;
        warm_b?;
        let reply = |member: Member, body: &'static str| {
            let (root, parent) = (root.clone(), parent.clone());
            async move {
                publish_message(
                    &member,
                    PublishTarget::Reply {
                        root: &root,
                        parent: &parent,
                    },
                    body,
                    laravel::str::uuid(),
                )
                .await
            }
        };
        let (from_first, from_second) = tokio::join!(reply(first, "Da primeira"), reply(second, "Da segunda"));
        assert!(from_first.is_ok() && from_second.is_ok());
        let threads = Channel::query()
            .filter(Channel::root_channel_id.eq(root_id) & Channel::kind.eq(ConversationKind::Thread))
            .get()
            .await?;
        assert_eq!(threads.len(), 1);
        let replies = Message::query()
            .filter(Message::channel_id.eq(threads[0].id))
            .order_by(Message::sequence)
            .get()
            .await?;
        assert_eq!(replies.iter().map(|reply| reply.sequence).collect::<Vec<_>>(), [1, 2]);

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
