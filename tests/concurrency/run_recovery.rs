use crate::support;

use app::actions::device_grants::revoke_grant;
use std::sync::Arc;
use std::time::Duration;

use app::actions::messages::{PublishTarget, publish_message};
use app::actions::runs::enqueue;
use app::models::{Agent, Channel, Member, Message, Run, RunStatus, Workspace};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::{db, event};
use support::world::{World, world};
use tokio::sync::Notify;

/// No `refresh_database`: each test runs in one transaction there, and the concurrent calls need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

/// A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
async fn checked_then_deleted(
    checked: Result<laravel::Result<()>, tokio::task::JoinError>,
    world: World,
) -> laravel::Result<()> {
    Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id))
        .delete()
        .await?;
    Workspace::find_or_fail(world.workspace.id).await?.delete().await?;
    world.owner.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

#[laravel::test(app = shared_database)]
async fn a_mention_and_the_grant_revocation_at_once_leave_the_agent_paused_with_no_active_run(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    let (owner, channel, grant, agent_id) = (
        world.member.clone(),
        world.general.clone(),
        world.grant.clone(),
        agent.id,
    );
    let actor = world.owner.clone();
    let checked = laravel::task::spawn(async move {
        // Two parked connections, so neither call waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;
        let (mentioned, revoked) = tokio::join!(
            publish_message(
                &owner,
                PublishTarget::Conversation(&channel),
                "@revisor oi",
                laravel::str::uuid()
            ),
            revoke_grant(&actor, &grant),
        );
        assert!(mentioned.is_ok(), "the mention failed");
        assert!(revoked.is_ok(), "{revoked:?}");

        assert!(Agent::find_or_fail(agent_id).await?.is_paused());
        let active = Run::query()
            .filter(Run::agent_id.eq(agent_id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
            .count()
            .await?;
        assert_eq!(active, 0);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world).await
}

#[laravel::test(app = shared_database)]
async fn a_revocation_waits_for_the_run_a_mention_is_creating_and_then_stops_it(
    _app: Application,
) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    let revoker = world.owner.clone();
    let (member, channel_id, grant, agent_for_task) = (
        world.member.clone(),
        world.general.id,
        world.grant.clone(),
        agent.clone(),
    );
    let checked = laravel::task::spawn(async move {
        let (queued, release) = (Arc::new(Notify::new()), Arc::new(Notify::new()));
        let (queued_here, release_here) = (queued.clone(), release.clone());
        let mention = laravel::task::spawn(async move {
            db::transaction(async |tx| {
                let mut channel = Channel::query()
                    .filter(Channel::id.eq(channel_id))
                    .lock_for_update()
                    .first_or_fail()
                    .await?;
                let trigger = create!(Message {
                    channel_id: channel.id,
                    member_id: member.id,
                    sequence: 1,
                    body: "@revisor oi",
                    client_id: laravel::str::uuid(),
                })
                .await?;
                update!(channel {
                    last_sequence: trigger.sequence
                })
                .await?;
                enqueue(tx, &trigger, &agent_for_task, &mut channel, None).await?;
                queued_here.notify_one();
                release_here.notified().await;

                Ok(())
            })
            .await
        });
        queued.notified().await;

        let mut revocation = laravel::task::spawn(async move { revoke_grant(&revoker, &grant).await });
        let early = tokio::time::timeout(Duration::from_millis(300), &mut revocation).await;
        assert!(early.is_err(), "revoke_grant should wait for the Agent lock: {early:?}");

        release.notify_one();
        mention.await??;
        revocation.await??;

        assert!(Agent::find_or_fail(agent.id).await?.is_paused());
        let runs = Run::query().filter(Run::agent_id.eq(agent.id)).get().await?;
        assert_eq!(runs.len(), 1);
        assert_eq!(runs[0].status, RunStatus::Stopped);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world).await
}
