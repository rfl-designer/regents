use crate::support;

use app::actions::device_channel::Presence;
use app::actions::messages::{PublishTarget, publish_message};
use app::actions::runs::{dispatch, enqueue};
use app::models::{Channel, Member, Message, Run, RunStatus, RunTrigger, User, Workspace};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::{db, event};
use regents_protocol::channel::ServerMessage;
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

/// No `refresh_database`: each test runs in one transaction there, and the concurrent calls need
/// their own pool connections. This uses the migrated database of `DATABASE_URL`.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

/// A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
async fn checked_then_deleted(
    checked: Result<laravel::Result<()>, tokio::task::JoinError>,
    world: World,
    extra_users: Vec<User>,
) -> laravel::Result<()> {
    Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id))
        .delete()
        .await?;
    Workspace::find_or_fail(world.workspace.id).await?.delete().await?;
    world.owner.delete().await?;
    for user in extra_users {
        user.delete().await?;
    }

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

#[laravel::test(app = shared_database)]
async fn two_dispatches_at_once_start_the_run_once(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await;
    let trigger = create!(Message {
        channel_id: world.general.id,
        member_id: world.member.id,
        sequence: 1,
        body: "@revisor oi",
        client_id: laravel::str::uuid(),
    })
    .await?;
    db::transaction(async |tx| {
        let mut channel = Channel::query()
            .filter(Channel::id.eq(world.general.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        update!(channel {
            last_sequence: trigger.sequence
        })
        .await?;
        enqueue(tx, &trigger, &agent, &mut channel, None).await
    })
    .await?;

    let device_id = world.device.id;
    let agent_id = agent.id;
    let checked = laravel::task::spawn(async move {
        // Two parked connections, so neither call waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;
        let (first, second) = tokio::join!(dispatch(device_id), dispatch(device_id));
        first?;
        second?;

        assert!(matches!(daemon.recv().await, Some(ServerMessage::RunStart { .. })));
        assert!(daemon.recv().await.is_none(), "the run must start once");
        let running = Run::query()
            .filter(Run::agent_id.eq(agent_id))
            .filter(Run::status.eq(RunStatus::Running))
            .count()
            .await?;
        assert_eq!(running, 1);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world, Vec::new()).await
}

#[laravel::test(app = shared_database)]
async fn two_dispatches_at_once_start_one_of_two_queued_runs_of_a_session(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await;
    let mut triggers = Vec::new();
    for sequence in 1..=2 {
        triggers.push(
            create!(Message {
                channel_id: world.general.id,
                member_id: world.member.id,
                sequence: sequence,
                body: "@revisor oi",
                client_id: laravel::str::uuid(),
            })
            .await?,
        );
    }
    db::transaction(async |tx| {
        let mut channel = Channel::query()
            .filter(Channel::id.eq(world.general.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        update!(channel { last_sequence: 2 }).await?;
        enqueue(tx, &triggers[0], &agent, &mut channel, None).await
    })
    .await?;
    let (channel_id, message_id) = (world.general.id, triggers[1].id);
    Run::factory()
        .for_(Run::agent, &agent)
        .state(move |run, _| run.channel_id(channel_id).message_id(message_id))
        .create()
        .await?;

    let device_id = world.device.id;
    let agent_id = agent.id;
    let checked = laravel::task::spawn(async move {
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;
        let (first, second) = tokio::join!(dispatch(device_id), dispatch(device_id));
        first?;
        second?;

        assert!(matches!(daemon.recv().await, Some(ServerMessage::RunStart { .. })));
        assert!(daemon.recv().await.is_none(), "one Session starts one Run");
        let running = Run::query()
            .filter(Run::agent_id.eq(agent_id))
            .filter(Run::status.eq(RunStatus::Running))
            .count()
            .await?;
        assert_eq!(running, 1);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world, Vec::new()).await
}

#[laravel::test(app = shared_database)]
async fn two_members_mentioning_at_once_share_one_queued_run(_app: Application) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let bia = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &bia, &world.general).await).await?;
    let bia_user = User::find_or_fail(bia.user_id).await?;

    let (owner, channel, agent_id) = (world.member.clone(), world.general.clone(), agent.id);
    let bia_for_task = bia.clone();
    let checked = laravel::task::spawn(async move {
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;
        let (first, second) = tokio::join!(
            publish_message(
                &owner,
                PublishTarget::Conversation(&channel),
                "@revisor um",
                laravel::str::uuid()
            ),
            publish_message(
                &bia_for_task,
                PublishTarget::Conversation(&channel),
                "@revisor dois",
                laravel::str::uuid()
            ),
        );
        assert!(first.is_ok() && second.is_ok());

        let runs = Run::query().filter(Run::agent_id.eq(agent_id)).get().await?;
        assert_eq!(runs.len(), 1);
        assert_eq!(
            RunTrigger::query()
                .filter(RunTrigger::run_id.eq(runs[0].id))
                .count()
                .await?,
            2
        );
        let replies = Message::query().filter(Message::agent_id.eq(agent_id)).count().await?;
        assert_eq!(replies, 1);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world, vec![bia_user]).await
}
