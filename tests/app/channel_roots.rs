use crate::support;

use app::actions::channel_agents::remove_agent;
use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::device_grants::revoke_grant;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::runs;
use app::models::{
    Agent, AgentSession, AuditAction, AuditEvent, AuditSubject, BoardColumn, Channel, ChannelRoot, ChannelVisibility,
    ConversationKind, Device, DeviceGrant, Member, MemberRole, Run, RunStatus, Task, User, WaitReason,
};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use serde_json::json;
use support::fake_daemon::FakeDaemon;
use support::world::{World, run_count, runs_of, world};

async fn daemon_of(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

/// The `run_id` and the `root` of the next `run.start`.
async fn run_start(daemon: &mut FakeDaemon) -> (i64, String) {
    match daemon.recv().await {
        Some(ServerMessage::RunStart { run_id, root, .. }) => (run_id, root),
        other => panic!("expected run.start, got {other:?}"),
    }
}

async fn finish(daemon: &mut FakeDaemon, run_id: i64) {
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence: 1,
            event: RunEvent::Finished {
                result: FinishResult::Completed,
                exit_code: Some(0),
                error: None,
                tokens: Tokens {
                    input: 0,
                    cache_write: 0,
                    cache_read: 0,
                    output: 0,
                },
                stderr: None,
            },
        })
        .await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence: 1 }));
}

/// The root of the next `run.start`, after it ends.
async fn root_of_next_run(daemon: &mut FakeDaemon) -> String {
    let (run_id, root) = run_start(daemon).await;
    finish(daemon, run_id).await;

    root
}

fn root_url(world: &World, channel: &Channel, device: &Device) -> String {
    format!("{}/roots/{}", world.channel_url(channel), device.id)
}

async fn set_root(app: &Application, world: &World, channel: &Channel, folder: &str) {
    app.put(root_url(world, channel, &world.device))
        .acting_as(&world.owner)
        .json(json!({ "folder": folder }))
        .await
        .assert_redirect_to(world.channel_url(channel));
}

async fn roots_of(channel: &Channel) -> laravel::Result<Vec<ChannelRoot>> {
    ChannelRoot::query()
        .filter(ChannelRoot::channel_id.eq(channel.id))
        .get()
        .await
}

async fn events() -> laravel::Result<Vec<AuditEvent>> {
    AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(AuditSubject::ChannelRoot))
        .order_by(AuditEvent::id)
        .get()
        .await
}

async fn status_of(run: &Run) -> laravel::Result<(RunStatus, Option<WaitReason>, String)> {
    let run = Run::find_or_fail(run.id).await?;

    Ok((run.status, run.wait_reason, run.root.unwrap_or_default()))
}

async fn thread_of_general(world: &World) -> laravel::Result<Channel> {
    let root_id = world.general.id;

    Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(move |channel, _| channel.kind(ConversationKind::Thread).root_channel_id(root_id))
        .create()
        .await
}

async fn member_of(world: &World, role: MemberRole) -> laravel::Result<User> {
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    User::find_or_fail(member.user_id).await
}

#[laravel::test]
async fn a_channel_run_starts_in_its_channel_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let (run_id, root) = run_start(&mut daemon).await;
    assert_eq!(root, "/r/x");
    assert_eq!(runs_of(&agent).await?[0].root.as_deref(), Some("/r/x"));
    assert_eq!(runs_of(&agent).await?[0].id, run_id);

    Ok(())
}

#[laravel::test]
async fn threads_and_tasks_inherit_the_channel_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r/home").await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let mut daemon = daemon_of(&world).await;
    let board = format!("{}/board", world.channel_url(&world.general));
    app.post(board)
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let done = BoardColumn::query()
        .filter(BoardColumn::name.eq("Done"))
        .first_or_fail()
        .await?
        .id;
    let agent = Agent::query().first_or_fail().await?;

    let parent = world.say(&app, &world.general, "Raiz").await;
    let parent_id = parent.json()["message"]["id"].as_i64().expect("a message id");
    app.post(format!(
        "{}/messages/{parent_id}/replies",
        world.channel_url(&world.general)
    ))
    .acting_as(&world.owner)
    .json(json!({ "body": "@revisor na thread", "client_id": laravel::str::uuid() }))
    .await
    .assert_status(201);
    let in_thread = root_of_next_run(&mut daemon).await;

    app.post(format!("{}/columns", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({
            "name": "Etapa", "kind": "agent", "agent_id": agent.id, "instruction": "Faça.",
            "next_column_id": done, "position": 1,
        }))
        .await
        .assert_redirect();
    let column = BoardColumn::query()
        .filter(BoardColumn::name.eq("Etapa"))
        .first_or_fail()
        .await?
        .id;
    app.post(format!("{}/tasks", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({ "column_id": column, "title": "A", "description": "Escreva ola.txt" }))
        .await
        .assert_redirect();
    let in_task = root_of_next_run(&mut daemon).await;

    assert_eq!((in_thread.as_str(), in_task.as_str()), ("/r/x", "/r/x"));

    Ok(())
}

#[laravel::test]
async fn one_agent_runs_in_two_channel_roots_together(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    let second = world.channel().await?;
    world.enroll(&second, &agent).await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    set_root(&app, &world, &second, "/r/y").await;
    let mut daemon = daemon_of(&world).await;

    world
        .say(&app, &world.general, "@revisor aqui")
        .await
        .assert_status(201);
    world.say(&app, &second, "@revisor ali").await.assert_status(201);

    let roots = [run_start(&mut daemon).await.1, run_start(&mut daemon).await.1];
    assert_eq!(roots, ["/r/x", "/r/y"]);
    assert_eq!(run_count(RunStatus::Running).await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_channel_without_a_root_and_a_direct_message_use_the_agent_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let in_channel = root_of_next_run(&mut daemon).await;
    set_root(&app, &world, &world.general, "/r/x").await;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent)).await?;

    world.say(&app, &direct, "oi").await.assert_status(201);

    assert_eq!(in_channel, "/r/home");
    assert_eq!(root_of_next_run(&mut daemon).await, "/r/home");

    Ok(())
}

#[laravel::test]
async fn two_agents_in_one_channel_root_wait_for_each_other(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let first = world.agent("a", "/r/a").await?;
    let second = world.agent("b", "/r/b").await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@a e @b").await.assert_status(201);

    let (started, root) = run_start(&mut daemon).await;
    assert_eq!((started, root.as_str()), (runs_of(&first).await?[0].id, "/r/x"));
    assert_eq!(
        status_of(&runs_of(&second).await?[0]).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy), String::new())
    );

    Ok(())
}

#[laravel::test]
async fn a_direct_message_in_the_device_root_holds_a_channel_root_below(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let direct_agent = world.agent("dono", "/r").await?;
    let channel_agent = world.agent("revisor", "/r/b").await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let mut daemon = daemon_of(&world).await;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(direct_agent)).await?;
    world.say(&app, &direct, "oi").await.assert_status(201);
    let (_, direct_root) = run_start(&mut daemon).await;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    assert_eq!(direct_root, "/r");
    assert_eq!(
        status_of(&runs_of(&channel_agent).await?[0]).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy), String::new())
    );

    Ok(())
}

#[laravel::test]
async fn a_run_waiting_for_its_channel_root_does_not_hold_the_agent_in_another_channel_root(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let holder = world.agent("b", "/r/b").await?;
    // Its own root holds both ChannelRoots: the waiting Run must hold its ChannelRoot, not this one.
    let agent = world.agent("a", "/r").await?;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    set_root(&app, &world, &other, "/r/y").await;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@b oi").await.assert_status(201);
    run_start(&mut daemon).await;

    world.say(&app, &world.general, "@a aqui").await.assert_status(201);
    world.say(&app, &other, "@a ali").await.assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(
        status_of(&runs[0]).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy), String::new())
    );
    assert_eq!(
        status_of(&runs[1]).await?,
        (RunStatus::Running, None, "/r/y".to_owned())
    );
    assert_eq!(runs_of(&holder).await?[0].status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn owner_and_admin_set_the_root_and_a_member_cannot(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let admin = member_of(&world, MemberRole::Admin).await?;
    let member = member_of(&world, MemberRole::Member).await?;
    let url = root_url(&world, &world.general, &world.device);

    app.put(&url)
        .acting_as(&member)
        .json(json!({ "folder": "/r/x" }))
        .await
        .assert_forbidden();
    app.delete(&url).acting_as(&member).await.assert_forbidden();
    assert!(roots_of(&world.general).await?.is_empty());

    set_root(&app, &world, &world.general, "/r/x").await;
    app.put(&url)
        .acting_as(&admin)
        .json(json!({ "folder": "/r/y" }))
        .await
        .assert_redirect_to(world.channel_url(&world.general));

    let roots = roots_of(&world.general).await?;
    assert_eq!(roots.len(), 1);
    assert_eq!(
        (roots[0].device_id, roots[0].folder.as_str()),
        (world.device.id, "/r/y")
    );
    let created = &events().await?[0];
    assert_eq!(created.action, AuditAction::Created);
    assert_eq!(created.subject_id, world.general.id);
    assert_eq!(created.subject_name, format!("{} · mac-da-ana", world.general.name));
    assert_eq!(created.user_id, Some(world.owner.id));
    assert_eq!(
        created.after.as_ref().map(|after| &after.0),
        Some(&json!({ "folder": "/r/x", "device": "mac-da-ana", "channel_id": world.general.id }))
    );

    Ok(())
}

#[laravel::test]
async fn a_folder_outside_the_grant_or_with_dots_is_refused(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let url = root_url(&world, &world.general, &world.device);

    for folder in ["/outside", "/r/../etc", "relativa", "/rx", "//r", "/r/a\nb", "/r/a\0b"] {
        app.put(&url)
            .acting_as(&world.owner)
            .json(json!({ "folder": folder }))
            .await
            .assert_invalid_messages(&[("folder", "A pasta precisa ficar dentro de uma pasta do DeviceGrant.")]);
    }

    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({ "folder": format!("/r/{}", "a".repeat(4096)) }))
        .await
        .assert_invalid_messages(&[("folder", "A pasta tem até 4096 caracteres.")]);

    assert!(roots_of(&world.general).await?.is_empty());
    assert!(events().await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn any_folder_of_the_active_grants_of_the_device_is_accepted(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    DeviceGrant::factory()
        .for_(DeviceGrant::device, &world.device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/s"])
        .create()
        .await?;

    set_root(&app, &world, &world.general, "/s/deep").await;

    assert_eq!(roots_of(&world.general).await?[0].folder, "/s/deep");

    Ok(())
}

#[laravel::test]
async fn unknown_device_direct_message_thread_or_foreign_channel_is_not_found(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    let stranger = Device::factory().for_(Device::user, &world.owner).create().await?;
    let foreign = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent)).await?;
    let thread = thread_of_general(&world).await?;
    db::transaction(async |tx| join_channel(tx, &world.member, &thread).await).await?;
    let body = json!({ "folder": "/r/x" });

    for (channel, device) in [
        (&world.general, &stranger),
        (&direct, &world.device),
        (&thread, &world.device),
        (&foreign, &world.device),
    ] {
        let url = root_url(&world, channel, device);
        app.put(&url)
            .acting_as(&world.owner)
            .json(&body)
            .await
            .assert_not_found();
        app.delete(&url).acting_as(&world.owner).await.assert_not_found();
    }

    assert_eq!(ChannelRoot::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn setting_the_same_folder_twice_keeps_one_row_and_one_event(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    set_root(&app, &world, &world.general, "/r/x").await;
    set_root(&app, &world, &world.general, "/r/x").await;

    assert_eq!(roots_of(&world.general).await?.len(), 1);
    assert_eq!(events().await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn changing_the_folder_records_old_and_new(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    set_root(&app, &world, &world.general, "/r/x").await;
    set_root(&app, &world, &world.general, "/r/y").await;

    assert_eq!(roots_of(&world.general).await?[0].folder, "/r/y");
    let events = events().await?;
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].action, AuditAction::Updated);
    let (before, after) = (events[1].before.as_ref().unwrap(), events[1].after.as_ref().unwrap());
    assert_eq!(
        before.0,
        json!({ "folder": "/r/x", "device": "mac-da-ana", "channel_id": world.general.id })
    );
    assert_eq!(
        after.0,
        json!({ "folder": "/r/y", "device": "mac-da-ana", "channel_id": world.general.id })
    );

    Ok(())
}

#[laravel::test]
async fn clearing_removes_the_row_and_clearing_again_changes_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let url = root_url(&world, &world.general, &world.device);

    for _ in 0..2 {
        app.delete(&url)
            .acting_as(&world.owner)
            .await
            .assert_redirect_to(world.channel_url(&world.general));
    }

    assert!(roots_of(&world.general).await?.is_empty());
    let events = events().await?;
    assert_eq!(events.len(), 2);
    assert_eq!(events[1].action, AuditAction::Removed);
    assert_eq!(events[1].after, None);

    Ok(())
}

async fn session_of(agent: &Agent, channel: &Channel) -> laravel::Result<AgentSession> {
    AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(channel.id))
        .first_or_fail()
        .await
}

async fn session(agent: &Agent, channel: &Channel) -> laravel::Result<AgentSession> {
    create!(AgentSession {
        agent_id: agent.id,
        channel_id: channel.id,
        native_session_id: Some("nativa".to_owned()),
    })
    .await
}

/// Whether the native session was dropped for a reseed, and the version.
async fn reseeded(agent: &Agent, channel: &Channel) -> laravel::Result<(bool, bool, i32)> {
    let session = session_of(agent, channel).await?;

    Ok((session.reseed, session.native_session_id.is_none(), session.version))
}

#[laravel::test]
async fn changing_the_root_reseeds_the_sessions_of_that_device_only(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    let thread = thread_of_general(&world).await?;
    let elsewhere = world.channel().await?;
    let other_device = Device::factory().for_(Device::user, &world.owner).create().await?;
    let other_grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &other_device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .create()
        .await?;
    let remote = Agent::factory()
        .for_(Agent::workspace, &world.workspace)
        .for_(Agent::device_grant, &other_grant)
        .state(|agent, _| agent.name("remoto").root("/work"))
        .create()
        .await?;
    for (agent, channel) in [
        (&agent, &world.general),
        (&agent, &thread),
        (&agent, &elsewhere),
        (&remote, &world.general),
    ] {
        session(agent, channel).await?;
    }

    set_root(&app, &world, &world.general, "/r/x").await;

    assert_eq!(reseeded(&agent, &world.general).await?, (true, true, 1));
    assert_eq!(reseeded(&agent, &thread).await?, (true, true, 1));
    assert_eq!(reseeded(&agent, &elsewhere).await?, (false, false, 0));
    assert_eq!(reseeded(&remote, &world.general).await?, (false, false, 0));

    set_root(&app, &world, &world.general, "/r/x").await;
    assert_eq!(reseeded(&agent, &world.general).await?.2, 1);

    app.delete(root_url(&world, &world.general, &world.device))
        .acting_as(&world.owner)
        .await
        .assert_redirect();
    assert_eq!(reseeded(&agent, &world.general).await?.2, 2);
    assert_eq!(reseeded(&remote, &world.general).await?.2, 0);

    Ok(())
}

#[laravel::test]
async fn setting_the_root_dispatches_the_queued_run_with_the_new_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("holder", "/r/home").await?;
    let waiting = world.agent_outside("revisor", "/r/home").await?;
    let other = world.channel().await?;
    world.enroll(&other, &waiting).await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@holder oi").await.assert_status(201);
    run_start(&mut daemon).await;
    world.say(&app, &other, "@revisor oi").await.assert_status(201);
    let run = runs_of(&waiting).await?.remove(0);
    assert_eq!(run.wait_reason, Some(WaitReason::RootBusy));

    set_root(&app, &world, &other, "/r/x").await;

    let (started, root) = run_start(&mut daemon).await;
    assert_eq!((started, root.as_str()), (run.id, "/r/x"));
    assert_eq!(status_of(&run).await?, (RunStatus::Running, None, "/r/x".to_owned()));

    Ok(())
}

#[laravel::test]
async fn a_folder_inside_the_root_another_channel_runs_in_still_waits(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    // The New Agent form gives the grant folder as the root, and it holds every folder Pastas can offer.
    let agent = world.agent("revisor", "/r").await?;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    run_start(&mut daemon).await;
    world.say(&app, &other, "@revisor oi").await.assert_status(201);
    let run = runs_of(&agent)
        .await?
        .into_iter()
        .find(|run| run.channel_id == other.id)
        .unwrap();

    set_root(&app, &world, &other, "/r/x").await;

    let (status, reason, _) = status_of(&run).await?;
    assert_eq!((status, reason), (RunStatus::Queued, Some(WaitReason::RootBusy)));

    Ok(())
}

async fn second_grant(world: &World, folder: &str) -> laravel::Result<DeviceGrant> {
    DeviceGrant::factory()
        .for_(DeviceGrant::device, &world.device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&[folder])
        .create()
        .await
}

async fn agent_of(
    world: &World,
    grant: &DeviceGrant,
    name: &'static str,
    root: &'static str,
) -> laravel::Result<Agent> {
    let agent = Agent::factory()
        .for_(Agent::workspace, &world.workspace)
        .for_(Agent::device_grant, grant)
        .state(move |agent, _| agent.name(name).root(root))
        .create()
        .await?;
    world.enroll(&world.general, &agent).await?;

    Ok(agent)
}

#[laravel::test]
async fn a_column_agent_outside_the_channel_runs_the_task_in_the_channel_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let mut daemon = daemon_of(&world).await;
    let board = format!("{}/board", world.channel_url(&world.general));
    app.post(board)
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let done = BoardColumn::query()
        .filter(BoardColumn::name.eq("Done"))
        .first_or_fail()
        .await?
        .id;
    app.post(format!("{}/columns", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({
            "name": "Etapa", "kind": "agent", "agent_id": agent.id, "instruction": "Faça.",
            "next_column_id": done, "position": 1,
        }))
        .await
        .assert_redirect();
    let column = BoardColumn::query()
        .filter(BoardColumn::name.eq("Etapa"))
        .first_or_fail()
        .await?
        .id;
    app.post(format!("{}/tasks", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .json(json!({ "column_id": column, "title": "A", "description": "Escreva ola.txt" }))
        .await
        .assert_redirect();
    root_of_next_run(&mut daemon).await;
    let task = Task::query().first_or_fail().await?;
    let outside = world.agent_outside("fora", "/r/home").await?;

    // The task flow requires the participation, so the `Run` comes from the factory.
    let thread = Channel::find_or_fail(task.channel_id).await?;
    let run = Run::factory()
        .for_(Run::agent, &outside)
        .for_(Run::channel, &thread)
        .create()
        .await?;
    create!(AgentSession {
        agent_id: outside.id,
        channel_id: thread.id
    })
    .await?;
    runs::dispatch(world.device.id).await?;

    assert_eq!(run_start(&mut daemon).await, (run.id, "/r/x".to_owned()));
    assert_eq!(Run::find_or_fail(run.id).await?.root.as_deref(), Some("/r/x"));

    Ok(())
}

#[laravel::test]
async fn with_two_grants_only_the_agent_whose_grant_holds_the_root_uses_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let inside = world.agent("dentro", "/r/home").await?;
    let other = second_grant(&world, "/s").await?;
    agent_of(&world, &other, "fora", "/s/home").await?;
    set_root(&app, &world, &world.general, "/r/x").await;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@dentro oi").await.assert_status(201);
    world.say(&app, &world.general, "@fora oi").await.assert_status(201);

    assert_eq!(run_start(&mut daemon).await.1, "/r/x");
    assert_eq!(run_start(&mut daemon).await.1, "/s/home");
    assert_eq!(runs_of(&inside).await?[0].root.as_deref(), Some("/r/x"));

    Ok(())
}

#[laravel::test]
async fn a_root_outside_the_new_grant_falls_back_and_comes_back_when_a_grant_holds_it(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let old = second_grant(&world, "/s").await?;
    let stale = agent_of(&world, &old, "velho", "/s/home").await?;
    set_root(&app, &world, &world.general, "/s/x").await;
    let mut daemon = daemon_of(&world).await;
    revoke_grant(&world.owner, &old).await?;
    world.agent("novo", "/r/home").await?;

    world.say(&app, &world.general, "@novo oi").await.assert_status(201);
    let fallback = root_of_next_run(&mut daemon).await;

    let fresh = second_grant(&world, "/s").await?;
    agent_of(&world, &fresh, "volta", "/s/home").await?;
    world.say(&app, &world.general, "@volta oi").await.assert_status(201);
    let back = root_of_next_run(&mut daemon).await;

    assert_eq!((fallback.as_str(), back.as_str()), ("/r/home", "/s/x"));
    assert_eq!(roots_of(&world.general).await?[0].folder, "/s/x");
    assert!(runs_of(&stale).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn removing_the_last_agent_of_the_device_keeps_the_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r/home").await?;
    set_root(&app, &world, &world.general, "/r/x").await;

    remove_agent(&world.general, &agent).await?;

    assert_eq!(roots_of(&world.general).await?[0].folder, "/r/x");

    Ok(())
}

#[laravel::test]
async fn an_admin_outside_a_private_channel_sees_the_event_hidden(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let admin = member_of(&world, MemberRole::Admin).await?;
    let private = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.name("secreto").visibility(ChannelVisibility::Private))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &world.member, &private).await).await?;
    set_root(&app, &world, &private, "/r/x").await;
    set_root(&app, &world, &private, "/r/y").await;
    app.delete(root_url(&world, &private, &world.device))
        .acting_as(&world.owner)
        .await
        .assert_redirect_to(world.channel_url(&private));
    let audit = format!("/workspaces/{}/audit-events", world.workspace.id);

    let page = app.get(&audit).acting_as(&admin).await.assert_inertia();
    for row in 0..3 {
        page.equals(&format!("audit.rows.{row}.subject_name"), "regents:hidden")
            .missing(&format!("audit.rows.{row}.before.channel_id"))
            .missing(&format!("audit.rows.{row}.after.channel_id"));
    }
    app.get(&audit)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.0.subject_name", "secreto · mac-da-ana");

    Ok(())
}

#[laravel::test]
async fn the_device_audit_tab_does_not_show_channel_roots(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let url = format!(
        "/workspaces/{}/devices/{}/audit-events",
        world.workspace.id, world.device.id
    );
    let before = app.get(&url).acting_as(&world.owner).await.assert_ok().json()["rows"]
        .as_array()
        .map(Vec::len);

    set_root(&app, &world, &world.general, "/r/x").await;

    let after = app.get(&url).acting_as(&world.owner).await.assert_ok().json()["rows"]
        .as_array()
        .map(Vec::len);
    assert_eq!(events().await?.len(), 1);
    assert_eq!(before, after);

    Ok(())
}
