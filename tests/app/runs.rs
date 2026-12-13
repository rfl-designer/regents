use crate::support;

use app::actions::device_channel::Presence;
use app::actions::read_markers::unread_count;
use app::events::{AgentUpdated, RunUpdated};
use app::models::{
    Agent, AgentActivity, AutonomyLevel, DeviceGrant, Member, Message, Run, RunCause, RunStatus, WaitReason,
};
use laravel::event;
use laravel::model::update;
use laravel::testing::prelude::*;
use regents_protocol::channel::{Autonomy, DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use support::fake_daemon::FakeDaemon;
use support::world::{World, run_count, runs_of, world};

async fn daemon_of(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

async fn run_start(daemon: &mut FakeDaemon) -> (i64, String, String, Option<String>, String) {
    match daemon.recv().await {
        Some(ServerMessage::RunStart {
            run_id,
            cli,
            root,
            native_session_id,
            input,
            ..
        }) => (run_id, cli, root, native_session_id, input),
        other => panic!("expected run.start, got {other:?}"),
    }
}

async fn reload(run: &Run) -> laravel::Result<Run> {
    Run::find_or_fail(run.id).await
}

/// A new session: the `Maestro` of every channel is its only colleague.
fn preamble(agent: &str, channel: &str) -> String {
    format!(
        "You are @{agent} in the Regents channel #{channel}. Members and other agents talk there.\n\
         Answer the messages that mention you. Your final text is posted in the channel as your reply.\n\n\
         ## Other agents here\n\n\
         The other agents of this channel and what each one does. An @name in what you post asks that agent \
         to work. For the current list, call the tool list_agents of the MCP server regents.\n\n\
         - @maestro: Chief of Staff do Workspace: organiza Channels, Boards, Routines e Agents.\n\n\
         ## Messages that mention you\n\n"
    )
}

#[laravel::test]
async fn with_the_device_offline_the_run_waits_and_starts_when_the_daemon_connects(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world
        .say(&app, &world.general, "@revisor revise")
        .await
        .assert_status(201);

    let run = runs_of(&agent).await?.remove(0);
    assert_eq!(
        (run.status, run.wait_reason),
        (RunStatus::Queued, Some(WaitReason::DeviceOffline))
    );

    let mut daemon = daemon_of(&world).await;
    let (run_id, cli, root, session, input) = run_start(&mut daemon).await;

    let trigger = Message::query().filter(Message::sequence.eq(1)).first_or_fail().await?;
    assert_eq!(
        (run_id, cli.as_str(), root.as_str(), session),
        (run.id, "claude", "/r", None)
    );
    assert_eq!(
        input,
        format!(
            "{}### Ana (member) at {}\n@revisor revise",
            preamble("revisor", &world.general.name),
            trigger.created_at
        )
    );
    let run = reload(&run).await?;
    assert_eq!(run.status, RunStatus::Running);
    assert_eq!(run.wait_reason, None);
    assert_eq!(run.root.as_deref(), Some("/r"));
    assert!(run.started_at.is_some());
    assert_eq!(run.input_sequence, Some(1));

    Ok(())
}

#[laravel::test]
async fn the_input_lists_every_trigger_message_in_order(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);

    let mut daemon = daemon_of(&world).await;
    let (.., input) = run_start(&mut daemon).await;

    let first = input.find("\n@revisor um").expect("the first trigger");
    let second = input.find("\n@revisor dois").expect("the second trigger");
    assert!(first < second);
    assert_eq!(input.matches("### Ana (member) at ").count(), 2);
    assert!(input.ends_with("\n@revisor dois"));
    let run = Run::query().first_or_fail().await?;
    assert_eq!(run.input_sequence, Some(3));

    Ok(())
}

#[laravel::test]
async fn a_mention_with_the_device_online_starts_the_run_at_once(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let events = event::fake();

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let (run_id, ..) = run_start(&mut daemon).await;
    let run = runs_of(&agent).await?.remove(0);
    assert_eq!((run.id, run.status), (run_id, RunStatus::Running));
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == run.id && event.payload.status == RunStatus::Running
    });
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Running
    });

    Ok(())
}

#[laravel::test]
async fn a_started_run_records_its_device(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    run_start(&mut daemon).await;
    let run = runs_of(&agent).await?.remove(0);
    assert_eq!((run.status, run.device_id), (RunStatus::Running, Some(world.device.id)));

    Ok(())
}

#[laravel::test]
async fn a_run_keeps_the_device_grant_it_started_with(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let queued = runs_of(&agent).await?.remove(0);
    assert_eq!((queued.status, queued.device_grant_id), (RunStatus::Queued, None));

    let mut daemon = daemon_of(&world).await;
    run_start(&mut daemon).await;
    let started = reload(&queued).await?;
    assert_eq!(
        (started.status, started.device_grant_id),
        (RunStatus::Running, Some(world.grant.id))
    );

    Ok(())
}

#[laravel::test]
async fn a_mention_after_the_run_started_queues_a_new_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_start(&mut daemon).await;

    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 2);
    assert_eq!(runs[0].status, RunStatus::Running);
    assert_eq!(
        (runs[1].status, runs[1].wait_reason),
        (RunStatus::Queued, Some(WaitReason::SessionBusy))
    );
    assert_ne!(runs[0].message_id, runs[1].message_id);

    Ok(())
}

#[laravel::test]
async fn the_same_agent_in_two_channels_waits_for_its_own_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let second = world.channel().await?;
    world.enroll(&second, &agent).await?;
    let mut daemon = daemon_of(&world).await;

    world
        .say(&app, &world.general, "@revisor aqui")
        .await
        .assert_status(201);
    let (first_id, ..) = run_start(&mut daemon).await;
    world.say(&app, &second, "@revisor ali").await.assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!((runs[0].id, runs[0].status), (first_id, RunStatus::Running));
    assert_eq!(
        (runs[1].status, runs[1].wait_reason),
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );

    Ok(())
}

#[laravel::test]
async fn two_runs_of_one_session_wait_for_each_other(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    let (first_id, ..) = run_start(&mut daemon).await;
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    let second = runs_of(&agent).await?.remove(1);
    assert_eq!(
        (second.status, second.wait_reason),
        (RunStatus::Queued, Some(WaitReason::SessionBusy))
    );

    finish(&daemon, first_id, 1).await;

    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: first_id,
            sequence: 1
        })
    );
    let (started, ..) = run_start(&mut daemon).await;
    assert_eq!(started, second.id);
    let second = reload(&second).await?;
    assert_eq!((second.status, second.wait_reason), (RunStatus::Running, None));

    Ok(())
}

#[laravel::test]
async fn a_full_grant_holds_the_next_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let first = world.agent("revisor", "/r").await?;
    let second = world.agent("lider", "/s").await?;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant { run_cap: Some(1) }).await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    let (first_id, ..) = run_start(&mut daemon).await;

    world.say(&app, &world.general, "@lider dois").await.assert_status(201);

    let held = runs_of(&second).await?.remove(0);
    assert_eq!(
        (held.status, held.wait_reason),
        (RunStatus::Queued, Some(WaitReason::CapReached))
    );
    assert_eq!(runs_of(&first).await?[0].status, RunStatus::Running);

    finish(&daemon, first_id, 1).await;

    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: first_id,
            sequence: 1
        })
    );
    let (started, ..) = run_start(&mut daemon).await;
    assert_eq!(started, held.id);
    let held = reload(&held).await?;
    assert_eq!((held.status, held.wait_reason), (RunStatus::Running, None));

    Ok(())
}

#[laravel::test]
async fn an_empty_cap_holds_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world.agent("lider", "/s").await?;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_start(&mut daemon).await;
    world.say(&app, &world.general, "@lider dois").await.assert_status(201);
    run_start(&mut daemon).await;

    assert_eq!(run_count(RunStatus::Running).await?, 2);

    Ok(())
}

#[laravel::test]
async fn dispatching_twice_sends_one_start(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    run_start(&mut daemon).await;

    app::actions::runs::dispatch(world.device.id).await?;
    app::actions::runs::dispatch(world.device.id).await?;

    assert!(
        daemon.recv().await.is_none(),
        "a second dispatch must not send another run.start"
    );

    Ok(())
}

#[laravel::test]
async fn overlapping_roots_start_in_the_order_of_the_triggers(app: Application) -> laravel::Result<()> {
    for (first, second) in [("pai", "filho"), ("filho", "pai")] {
        let world = world().await?;
        let pai = world.agent("pai", "/r").await?;
        let filho = world.agent("filho", "/r/sub").await?;
        world
            .say(&app, &world.general, &format!("@{first} vai"))
            .await
            .assert_status(201);
        world
            .say(&app, &world.general, &format!("@{second} vai"))
            .await
            .assert_status(201);

        let mut daemon = daemon_of(&world).await;
        let (started, ..) = run_start(&mut daemon).await;

        let (winner, loser) = if first == "pai" { (&pai, &filho) } else { (&filho, &pai) };
        let winner_run = runs_of(winner).await?.remove(0);
        let loser_run = runs_of(loser).await?.remove(0);
        assert_eq!((winner_run.id, winner_run.status), (started, RunStatus::Running));
        assert_eq!(
            (loser_run.status, loser_run.wait_reason),
            (RunStatus::Queued, Some(WaitReason::RootBusy))
        );
    }

    Ok(())
}

#[laravel::test]
async fn sibling_roots_run_together(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("a", "/r/a").await?;
    world.agent("b", "/r/b").await?;
    world.say(&app, &world.general, "@a e @b").await.assert_status(201);

    let mut daemon = daemon_of(&world).await;
    let (first, ..) = run_start(&mut daemon).await;
    let (second, ..) = run_start(&mut daemon).await;

    assert_ne!(first, second);
    assert_eq!(support::world::run_count(RunStatus::Running).await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_run_that_waits_for_its_agent_waits_for_the_device_when_it_goes_offline(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let second = world.channel().await?;
    world.enroll(&second, &agent).await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_start(&mut daemon).await;
    world.say(&app, &second, "@revisor dois").await.assert_status(201);
    let waiting = runs_of(&agent).await?.remove(1);
    assert_eq!(waiting.wait_reason, Some(WaitReason::RootBusy));
    let events = event::fake();

    daemon.disconnect();
    assert!(daemon.closed().await);

    assert_eq!(reload(&waiting).await?.wait_reason, Some(WaitReason::DeviceOffline));
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == waiting.id && event.payload.wait_reason == Some(WaitReason::DeviceOffline)
    });

    Ok(())
}

#[laravel::test]
async fn stopping_a_queued_run_stops_it_and_stopping_again_changes_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let run = runs_of(&agent).await?.remove(0);
    let url = format!("{}/runs/{}", world.channel_url(&world.general), run.id);
    let events = event::fake();

    app.delete(&url)
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json_path("run.id", run.id)
        .assert_json_path("run.status", "stopped")
        .assert_json_path("run.cause", "member")
        .assert_json_path("run.wait_reason", serde_json::Value::Null)
        .assert_json_path(
            "run.tokens",
            json!({ "input": 0, "cache_write": 0, "cache_read": 0, "output": 0 }),
        );
    let stopped = reload(&run).await?;
    assert_eq!(
        (stopped.status, stopped.cause, stopped.wait_reason),
        (RunStatus::Stopped, Some(RunCause::Member), None)
    );
    assert!(stopped.finished_at.is_some());
    assert_eq!(
        (
            stopped.input_tokens,
            stopped.cache_write_tokens,
            stopped.cache_read_tokens,
            stopped.output_tokens
        ),
        (0, 0, 0, 0)
    );
    events.assert_dispatched_times::<RunUpdated>(1);
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Idle
    });

    app.delete(&url)
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json_path("run.status", "stopped");
    let again = reload(&run).await?;
    assert_eq!(
        (again.status, again.finished_at),
        (RunStatus::Stopped, stopped.finished_at)
    );
    events.assert_dispatched_times::<RunUpdated>(1);

    Ok(())
}

#[laravel::test]
async fn stopping_a_finished_run_changes_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let mut run = runs_of(&agent).await?.remove(0);
    update!(run {
        status: RunStatus::Completed,
    })
    .await?;

    app.delete(format!("{}/runs/{}", world.channel_url(&world.general), run.id))
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json_path("run.status", "completed")
        .assert_json_path("run.cause", serde_json::Value::Null);
    assert_eq!(reload(&run).await?.status, RunStatus::Completed);

    Ok(())
}

#[laravel::test]
async fn only_a_participant_of_the_channel_of_the_run_stops_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (_, outside) = world.other_members().await?;
    let elsewhere = world.channel().await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let run = runs_of(&agent).await?.remove(0);

    app.delete(format!("{}/runs/{}", world.channel_url(&world.general), run.id))
        .acting_as(&outside)
        .await
        .assert_status(404);
    app.delete(format!("{}/runs/{}", world.channel_url(&elsewhere), run.id))
        .acting_as(&world.owner)
        .await
        .assert_status(404);
    app.delete(format!("{}/runs/{}", world.channel_url(&world.general), run.id + 1000))
        .acting_as(&world.owner)
        .await
        .assert_status(404);

    assert_eq!(reload(&run).await?.status, RunStatus::Queued);

    Ok(())
}

#[laravel::test]
async fn removing_the_agent_from_the_channel_stops_its_runs_there(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let elsewhere = world.channel().await?;
    world.enroll(&elsewhere, &agent).await?;
    world
        .say(&app, &world.general, "@revisor aqui")
        .await
        .assert_status(201);
    world.say(&app, &elsewhere, "@revisor ali").await.assert_status(201);

    app.delete(format!("{}/agents/{}", world.channel_url(&world.general), agent.id))
        .acting_as(&world.owner)
        .await
        .assert_redirect_to(world.channel_url(&world.general));

    let runs = runs_of(&agent).await?;
    let here = runs
        .iter()
        .find(|run| run.channel_id == world.general.id)
        .expect("a run here");
    let there = runs
        .iter()
        .find(|run| run.channel_id == elsewhere.id)
        .expect("a run there");
    assert_eq!((here.status, here.cause), (RunStatus::Stopped, Some(RunCause::Member)));
    assert_eq!(there.status, RunStatus::Queued);

    Ok(())
}

#[laravel::test]
async fn the_agent_message_counts_as_unread_for_every_member_of_the_channel(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (inside, _) = world.other_members().await?;
    let inside = Member::query()
        .filter(Member::user_id.eq(inside.id))
        .first_or_fail()
        .await?;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    assert_eq!(unread_count(inside.id, world.general.id).await?, 2);
    assert_eq!(unread_count(world.member.id, world.general.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_activity_events_reach_the_workspace_and_the_run_events_only_the_channel(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (inside, outside) = world.other_members().await?;
    let events = event::fake();

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id
            && event.activity == AgentActivity::Queued
            && event.recipient_user_ids.contains(&outside.id)
            && event.recipient_user_ids.contains(&inside.id)
    });
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.recipient_user_ids.contains(&inside.id)
            && event.recipient_user_ids.contains(&world.owner.id)
            && !event.recipient_user_ids.contains(&outside.id)
    });

    Ok(())
}

#[laravel::test]
async fn the_conversation_and_the_shell_show_the_run_and_the_activity(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let run = runs_of(&agent).await?.remove(0);

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.author.type", "member")
        .equals("conversation.messages.0.run", serde_json::Value::Null)
        .equals("conversation.messages.1.author.type", "agent")
        .equals("conversation.messages.1.author.agent_id", agent.id)
        .equals("conversation.messages.1.author.name", "revisor")
        .equals("conversation.messages.1.client_id", serde_json::Value::Null)
        .equals("conversation.messages.1.run.id", run.id)
        .equals("conversation.messages.1.run.status", "queued")
        .equals("conversation.messages.1.run.wait_reason", "device_offline")
        // The `Maestro` comes first by its name.
        .equals("conversation.agents.1.activity", "queued")
        .equals("conversation.agents.1.has_active_run", true)
        .equals("shell.agents.1.activity", "queued");

    Ok(())
}

#[laravel::test]
async fn an_agent_without_a_run_is_idle(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.agents.0.activity", "idle")
        .equals("conversation.agents.0.has_active_run", false)
        .equals("shell.agents.0.activity", "idle");

    Ok(())
}

async fn next_autonomy(daemon: &mut FakeDaemon) -> Autonomy {
    loop {
        match daemon.recv().await {
            Some(ServerMessage::RunStart { autonomy, .. }) => return autonomy,
            Some(_) => {}
            None => panic!("expected run.start, the daemon channel closed"),
        }
    }
}

#[laravel::test]
async fn the_defaults_of_an_agent_and_a_grant_are_edits_allowed_with_the_lock_on(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    let agent = Agent::find_or_fail(agent.id).await?;
    let grant = DeviceGrant::find_or_fail(world.grant.id).await?;

    assert_eq!(agent.autonomy, AutonomyLevel::EditsAllowed);
    assert_eq!(grant.autonomy_cap, AutonomyLevel::EditsAllowed);
    assert!(grant.approvals_locked);

    Ok(())
}

#[laravel::test]
async fn the_run_start_carries_edits_allowed_with_the_defaults_and_the_run_records_it(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    assert_eq!(next_autonomy(&mut daemon).await, Autonomy::EditsAllowed);
    let run = runs_of(&agent).await?.remove(0);
    assert_eq!(run.autonomy, Some(AutonomyLevel::EditsAllowed));

    Ok(())
}

#[laravel::test]
async fn the_run_start_carries_the_lower_of_the_agent_level_and_the_grant_cap(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("revisor", "/r").await?;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(agent {
        autonomy: AutonomyLevel::Autonomous
    })
    .await?;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    assert_eq!(next_autonomy(&mut daemon).await, Autonomy::EditsAllowed);
    finish(&daemon, run_id_of(&agent).await?, 1).await;

    update!(grant {
        autonomy_cap: AutonomyLevel::Supervised
    })
    .await?;
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    assert_eq!(next_autonomy(&mut daemon).await, Autonomy::Supervised);

    Ok(())
}

#[laravel::test]
async fn lowering_the_cap_keeps_the_level_of_a_running_run_and_changes_the_next_run_start(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    assert_eq!(next_autonomy(&mut daemon).await, Autonomy::EditsAllowed);
    let first = runs_of(&agent).await?.remove(0);

    update!(grant {
        autonomy_cap: AutonomyLevel::Supervised
    })
    .await?;

    assert_eq!(
        Run::find_or_fail(first.id).await?.autonomy,
        Some(AutonomyLevel::EditsAllowed)
    );
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    finish(&daemon, first.id, 1).await;
    assert_eq!(next_autonomy(&mut daemon).await, Autonomy::Supervised);
    let runs = runs_of(&agent).await?;
    assert_eq!(runs[0].autonomy, Some(AutonomyLevel::EditsAllowed));
    assert_eq!(runs[1].autonomy, Some(AutonomyLevel::Supervised));

    Ok(())
}

async fn run_id_of(agent: &Agent) -> laravel::Result<i64> {
    Ok(runs_of(agent).await?.remove(0).id)
}

async fn finish(daemon: &FakeDaemon, run_id: i64, sequence: i64) {
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence,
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
}
