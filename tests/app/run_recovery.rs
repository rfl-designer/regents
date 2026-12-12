use crate::support;

use app::actions::device_channel::Presence;
use app::actions::device_grants::revoke_grant;
use app::actions::devices::revoke_device;
use app::actions::members::remove_member;
use app::actions::runs::{reject, stop};
use app::events::{AgentUpdated, DeviceUpdated, RunUpdated};
use app::models::{
    Agent, AgentActivity, AgentSession, ApprovalRequest, ApprovalState, Channel, DeviceState, Member, MemberRole, Run,
    RunCause, RunStatus, SessionStart, User, WaitReason,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use laravel::{db, event};
use regents_protocol::channel::{DaemonMessage, DeviceRef, Hello, LiveRun, RejectReason, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, RunEvent};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

async fn reload(run: &Run) -> laravel::Result<Run> {
    Run::find_or_fail(run.id).await
}

fn hello_with(runs: Vec<LiveRun>) -> DaemonMessage {
    match FakeDaemon::default_hello() {
        DaemonMessage::Hello(hello) => DaemonMessage::Hello(Hello { runs, ..hello }),
        other => unreachable!("{other:?}"),
    }
}

async fn daemon_of(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

async fn run_start_id(daemon: &mut FakeDaemon) -> i64 {
    match daemon.recv().await {
        Some(ServerMessage::RunStart { run_id, .. }) => run_id,
        other => panic!("expected run.start, got {other:?}"),
    }
}

/// A `Run` of `agent` that is `Running` on a connected daemon, which the test then lets go.
async fn running_run(app: &Application, world: &World, body: &str) -> laravel::Result<(FakeDaemon, Run)> {
    let mut daemon = daemon_of(world).await;
    world.say(app, &world.general, body).await.assert_status(201);
    let run_id = run_start_id(&mut daemon).await;
    let run = Run::find_or_fail(run_id).await?;
    assert_eq!(run.status, RunStatus::Running);

    Ok((daemon, run))
}

/// The daemon asks for a permission of the `Run` and waits for the server to save it.
async fn ask_permission(daemon: &mut FakeDaemon, run: &Run) -> laravel::Result<ApprovalRequest> {
    daemon
        .send(DaemonMessage::Event {
            run_id: run.id,
            sequence: 1,
            event: RunEvent::ApprovalRequested(ApprovalAsk {
                key: "call-1".to_owned(),
                part: Some(0),
                action: ApprovalAction::Command {
                    command: "npm test".to_owned(),
                },
                reason: None,
                session_rules: vec![],
            }),
        })
        .await;
    assert!(matches!(daemon.recv().await, Some(ServerMessage::Ack { .. })));
    let approval = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.eq(run.id))
        .first_or_fail()
        .await?;
    assert_eq!(approval.state, ApprovalState::Pending);

    Ok(approval)
}

async fn state_of(approval: &ApprovalRequest) -> laravel::Result<ApprovalState> {
    Ok(ApprovalRequest::find_or_fail(approval.id).await?.state)
}

async fn hang_up(daemon: &mut FakeDaemon) {
    daemon.disconnect();
    assert!(daemon.closed().await);
}

#[laravel::test]
async fn a_running_run_the_hello_does_not_report_is_interrupted_with_process_lost(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (mut first, run) = running_run(&app, &world, "@revisor oi").await?;
    hang_up(&mut first).await;
    let events = event::fake();

    let mut second = FakeDaemon::connect(&world.device, Presence::default());
    second.send(hello_with(vec![])).await;
    second.recv().await;

    let run = reload(&run).await?;
    assert_eq!(
        (run.status, run.cause),
        (RunStatus::Interrupted, Some(RunCause::ProcessLost))
    );
    assert!(run.finished_at.is_some());
    assert_eq!(run.wait_reason, None);
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == run.id && event.payload.status == RunStatus::Interrupted
    });
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Idle
    });

    Ok(())
}

#[laravel::test]
async fn a_running_run_the_hello_reports_stays_running(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut first, run) = running_run(&app, &world, "@revisor oi").await?;
    hang_up(&mut first).await;

    let mut second = FakeDaemon::connect(&world.device, Presence::default());
    second
        .send(hello_with(vec![LiveRun {
            run_id: run.id,
            last_sequence: 0,
        }]))
        .await;
    second.recv().await;

    assert_eq!(reload(&run).await?.status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn a_reported_run_that_is_stopped_on_the_server_gets_run_stop_after_the_welcome(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut first, run) = running_run(&app, &world, "@revisor oi").await?;
    hang_up(&mut first).await;
    stop(&run).await?;
    assert_eq!(reload(&run).await?.status, RunStatus::Stopped);

    let mut second = FakeDaemon::connect(&world.device, Presence::default());
    second
        .send(hello_with(vec![LiveRun {
            run_id: run.id,
            last_sequence: 0,
        }]))
        .await;

    assert_eq!(
        second.recv().await,
        Some(ServerMessage::Welcome {
            device: DeviceRef {
                id: world.device.id,
                name: world.device.name.clone()
            },
            runs: vec![LiveRun {
                run_id: run.id,
                last_sequence: 0
            }],
        })
    );
    assert_eq!(second.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));
    assert_eq!(reload(&run).await?.status, RunStatus::Stopped);

    Ok(())
}

#[laravel::test]
async fn the_run_the_dispatch_of_the_same_hello_starts_is_not_interrupted(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let queued = runs_of(&agent).await?.remove(0);
    assert_eq!(queued.wait_reason, Some(WaitReason::DeviceOffline));

    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(hello_with(vec![])).await;
    daemon.recv().await;

    assert_eq!(run_start_id(&mut daemon).await, queued.id);
    let run = reload(&queued).await?;
    assert_eq!((run.status, run.cause), (RunStatus::Running, None));

    Ok(())
}

#[laravel::test]
async fn a_run_started_after_the_hello_arrived_is_not_interrupted(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut first, mut run) = running_run(&app, &world, "@revisor oi").await?;
    hang_up(&mut first).await;
    update!(run {
        started_at: Timestamp::from(laravel::now() + 1.minutes())
    })
    .await?;

    let mut second = FakeDaemon::connect(&world.device, Presence::default());
    second.send(hello_with(vec![])).await;
    second.recv().await;

    assert_eq!(reload(&run).await?.status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn the_presence_tick_interrupts_the_runs_of_a_device_away_for_more_than_10_minutes(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    hang_up(&mut daemon).await;
    let events = event::fake();

    app.travel(9.minutes());
    app.tick("device-presence").await?;
    assert_eq!(reload(&run).await?.status, RunStatus::Running);

    app.travel(11.minutes());
    app.tick("device-presence").await?;
    app.tick("device-presence").await?;

    let run = reload(&run).await?;
    assert_eq!(
        (run.status, run.cause),
        (RunStatus::Interrupted, Some(RunCause::DeviceAway))
    );
    assert!(run.finished_at.is_some());
    events.assert_dispatched_times::<RunUpdated>(1);
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Idle
    });

    Ok(())
}

#[laravel::test]
async fn the_away_interruption_ignores_an_online_device(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (_daemon, run) = running_run(&app, &world, "@revisor oi").await?;

    app.travel(11.minutes());
    app.tick("device-presence").await?;

    assert_eq!(reload(&run).await?.status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn revoking_the_device_stops_its_queued_and_running_runs_at_once(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;
    let (mut daemon, running) = running_run(&app, &world, "@revisor um").await?;
    world.say(&app, &other, "@revisor dois").await.assert_status(201);
    let queued = runs_of(&agent).await?.remove(1);
    assert_eq!(queued.status, RunStatus::Queued);
    let events = event::fake();

    revoke_device(&world.device).await?;

    for run in [&running, &queued] {
        let run = reload(run).await?;
        assert_eq!((run.status, run.cause), (RunStatus::Stopped, Some(RunCause::Member)));
        assert!(run.finished_at.is_some());
        assert!(!run.stopping);
        events.assert_dispatched_where::<RunUpdated>(|event| {
            event.payload.id == run.id && event.payload.status == RunStatus::Stopped
        });
    }
    assert!(Agent::find_or_fail(agent.id).await?.is_paused());
    events.assert_dispatched_where::<AgentUpdated>(|event| event.agent_id == agent.id && event.paused);
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Idle
    });
    events.assert_dispatched_where::<DeviceUpdated>(|event| {
        event.device_id == world.device.id && event.state == DeviceState::Revoked
    });
    assert_eq!(daemon.recv().await, Some(ServerMessage::Revoked));

    Ok(())
}

#[laravel::test]
async fn revoking_a_grant_with_a_running_run_stops_it_at_once_and_tells_the_daemon(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;

    revoke_grant(&world.owner, &world.grant).await?;

    let stopped = reload(&run).await?;
    assert_eq!(
        (stopped.status, stopped.cause),
        (RunStatus::Stopped, Some(RunCause::Member))
    );
    assert!(stopped.finished_at.is_some());
    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));

    Ok(())
}

#[laravel::test]
async fn a_late_finished_after_the_revocation_changes_nothing(app: Application) -> laravel::Result<()> {
    use regents_protocol::run::{FinishResult, RunEvent, Tokens};

    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    revoke_grant(&world.owner, &world.grant).await?;
    daemon.recv().await;

    daemon
        .send(DaemonMessage::Event {
            run_id: run.id,
            sequence: 1,
            event: RunEvent::Finished {
                result: FinishResult::Completed,
                exit_code: Some(0),
                error: None,
                tokens: Tokens {
                    input: 1,
                    cache_write: 0,
                    cache_read: 0,
                    output: 1,
                },
                stderr: None,
            },
        })
        .await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: run.id,
            sequence: 1
        })
    );

    assert_eq!(reload(&run).await?.status, RunStatus::Stopped);

    Ok(())
}

#[laravel::test]
async fn removing_the_device_owner_from_the_workspace_stops_the_runs_of_the_paused_agents(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(|member, _| member.role(MemberRole::Owner))
        .create()
        .await?;

    remove_member(&world.owner, &world.member)
        .await
        .expect("another owner remains");

    let stopped = reload(&run).await?;
    assert_eq!(
        (stopped.status, stopped.cause),
        (RunStatus::Stopped, Some(RunCause::Member))
    );
    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));

    Ok(())
}

fn runs_url(world: &World, agent_id: i64) -> String {
    format!("/workspaces/{}/agents/{agent_id}/runs", world.workspace.id)
}

fn agent_url(world: &World, agent_id: i64) -> String {
    format!("/workspaces/{}/agents/{agent_id}", world.workspace.id)
}

async fn admin_of(world: &World) -> laravel::Result<User> {
    let admin = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(|member, _| member.role(MemberRole::Admin))
        .create()
        .await?;

    User::find_or_fail(admin.user_id).await
}

#[laravel::test]
async fn stop_all_of_an_agent_of_another_workspace_gets_404(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let stranger = self::world().await?;

    app.delete(runs_url(&stranger, agent.id))
        .acting_as(&stranger.owner)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn stop_all_by_a_plain_member_gets_403_and_stops_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let (inside, _) = world.other_members().await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    app.delete(runs_url(&world, agent.id))
        .acting_as(&inside)
        .await
        .assert_forbidden();

    assert_eq!(runs_of(&agent).await?[0].status, RunStatus::Queued);

    Ok(())
}

#[laravel::test]
async fn stop_all_by_an_admin_stops_the_running_run_and_the_queue_in_every_channel(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let hidden = world.channel().await?;
    world.enroll(&hidden, &agent).await?;
    let admin = admin_of(&world).await?;
    let (mut daemon, running) = running_run(&app, &world, "@revisor um").await?;
    world.say(&app, &hidden, "@revisor dois").await.assert_status(201);
    let queued = runs_of(&agent).await?.remove(1);

    app.delete(runs_url(&world, agent.id))
        .acting_as(&admin)
        .await
        .assert_redirect_to(agent_url(&world, agent.id));

    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: running.id }));
    assert!(reload(&running).await?.stopping);
    let queued = reload(&queued).await?;
    assert_eq!(
        (queued.status, queued.cause),
        (RunStatus::Stopped, Some(RunCause::Member))
    );

    Ok(())
}

#[laravel::test]
async fn the_agent_page_lists_only_the_queue_of_channels_the_viewer_is_in(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let apart = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    world.enroll(&apart, &agent).await?;
    let (inside, outside) = world.other_members().await?;
    let inside_member = Member::query()
        .filter(Member::user_id.eq(inside.id) & Member::workspace_id.eq(world.workspace.id))
        .first_or_fail()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &inside_member, &apart).await).await?;
    let (_daemon, running) = running_run(&app, &world, "@revisor um").await?;
    world
        .say_as(&app, &inside, &apart, "@revisor dois", laravel::str::uuid())
        .await
        .assert_status(201);
    let queued = runs_of(&agent).await?.remove(1);

    app.get(agent_url(&world, agent.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("queue", 1)
        .equals("queue.0.id", running.id)
        .equals("queue.0.conversation_label", format!("#{}", world.general.name))
        .equals("queue.0.status", "running")
        .equals("hidden_count", 1);

    app.get(agent_url(&world, agent.id))
        .acting_as(&inside)
        .await
        .assert_inertia()
        .has_count("queue", 2)
        .equals("queue.1.id", queued.id)
        .equals("queue.1.conversation_label", format!("#{}", apart.name))
        .equals("queue.1.wait_reason", "agent_busy")
        .equals("hidden_count", serde_json::Value::Null);

    app.get(agent_url(&world, agent.id))
        .acting_as(&outside)
        .await
        .assert_inertia()
        .has_count("queue", 0)
        .equals("hidden_count", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn stopping_a_run_cancels_its_pending_request_without_telling_the_daemon(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut daemon, &run).await?;

    stop(&run).await?;

    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));
    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);
    assert!(daemon.recv().await.is_none());

    Ok(())
}

#[laravel::test]
async fn stopping_a_run_with_the_daemon_gone_cancels_its_pending_request(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut daemon, &run).await?;
    hang_up(&mut daemon).await;

    stop(&run).await?;

    assert_eq!(reload(&run).await?.status, RunStatus::Stopped);
    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);

    Ok(())
}

#[laravel::test]
async fn losing_the_process_cancels_the_pending_request(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut first, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut first, &run).await?;
    hang_up(&mut first).await;

    let mut second = FakeDaemon::connect(&world.device, Presence::default());
    second.send(hello_with(vec![])).await;
    second.recv().await;

    assert_eq!(reload(&run).await?.cause, Some(RunCause::ProcessLost));
    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);

    Ok(())
}

#[laravel::test]
async fn a_device_away_cancels_the_pending_request(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut daemon, &run).await?;
    hang_up(&mut daemon).await;

    app.travel(11.minutes());
    app.tick("device-presence").await?;
    app.tick("device-presence").await?;

    assert_eq!(reload(&run).await?.cause, Some(RunCause::DeviceAway));
    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);

    Ok(())
}

#[laravel::test]
async fn revoking_a_grant_cancels_the_pending_request(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut daemon, &run).await?;

    revoke_grant(&world.owner, &world.grant).await?;

    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);

    Ok(())
}

#[laravel::test]
async fn a_finished_event_cancels_the_pending_request(app: Application) -> laravel::Result<()> {
    use regents_protocol::run::{FinishResult, Tokens};

    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut daemon, &run).await?;

    daemon
        .send(DaemonMessage::Event {
            run_id: run.id,
            sequence: 2,
            event: RunEvent::Finished {
                result: FinishResult::Completed,
                exit_code: Some(0),
                error: None,
                tokens: Tokens {
                    input: 1,
                    cache_write: 0,
                    cache_read: 0,
                    output: 1,
                },
                stderr: None,
            },
        })
        .await;
    assert!(matches!(daemon.recv().await, Some(ServerMessage::Ack { .. })));

    assert_eq!(reload(&run).await?.status, RunStatus::Completed);
    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);

    Ok(())
}

#[laravel::test]
async fn a_rejected_run_cancels_the_pending_request(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = running_run(&app, &world, "@revisor oi").await?;
    let approval = ask_permission(&mut daemon, &run).await?;

    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.id,
            reason: RejectReason::RootMissing,
            detail: None,
        })
        .await;
    daemon.recv().await;

    assert_eq!(reload(&run).await?.status, RunStatus::Failed);
    assert_eq!(state_of(&approval).await?, ApprovalState::Cancelled);

    Ok(())
}

/// A `Run` that resumes `sessao-1`, running on the connected daemon.
async fn resuming_run(app: &Application, world: &World) -> laravel::Result<(FakeDaemon, Run)> {
    let (mut daemon, first) = running_run(app, world, "@revisor primeira").await?;
    for (sequence, event) in [
        (
            1,
            RunEvent::Started {
                native_session_id: "sessao-1".to_owned(),
            },
        ),
        (
            2,
            RunEvent::Finished {
                result: regents_protocol::run::FinishResult::Completed,
                exit_code: Some(0),
                error: None,
                tokens: regents_protocol::run::Tokens {
                    input: 1,
                    cache_write: 1,
                    cache_read: 1,
                    output: 1,
                },
                stderr: None,
            },
        ),
    ] {
        daemon
            .send(DaemonMessage::Event {
                run_id: first.id,
                sequence,
                event,
            })
            .await;
    }
    daemon.recv().await.expect("an ack");
    world
        .say(app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let run_id = match daemon.recv().await {
        Some(ServerMessage::RunStart {
            run_id,
            native_session_id,
            ..
        }) => {
            assert_eq!(native_session_id.as_deref(), Some("sessao-1"));
            run_id
        }
        other => panic!("expected run.start, got {other:?}"),
    };

    Ok((daemon, Run::find_or_fail(run_id).await?))
}

async fn session_of(run: &Run) -> laravel::Result<AgentSession> {
    AgentSession::query()
        .filter(AgentSession::agent_id.eq(run.agent_id) & AgentSession::channel_id.eq(run.channel_id))
        .first_or_fail()
        .await
}

#[laravel::test]
async fn session_lost_requeues_the_run_and_restarts_it_with_the_transcript(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = resuming_run(&app, &world).await?;

    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.id,
            reason: RejectReason::SessionLost,
            detail: None,
        })
        .await;

    let (second_id, native_session_id, input) = match daemon.recv().await {
        Some(ServerMessage::RunStart {
            run_id,
            native_session_id,
            input,
            ..
        }) => (run_id, native_session_id, input),
        other => panic!("expected run.start, got {other:?}"),
    };
    assert_eq!(second_id, run.id);
    assert_eq!(native_session_id, None);
    assert!(
        input.contains("## Earlier conversation (your previous session was lost; this is its history)"),
        "input: {input}"
    );
    assert!(input.contains("@revisor primeira"), "input: {input}");
    let restarted = reload(&run).await?;
    assert_eq!(restarted.status, RunStatus::Running);
    assert_eq!(restarted.error, None);
    assert_eq!(restarted.session_start, Some(SessionStart::Reseeded));
    assert!(!restarted.held);
    let session = session_of(&run).await?;
    assert_eq!(
        (session.native_session_id.clone(), session.reseed, session.version),
        (None, true, 1)
    );

    daemon
        .send(DaemonMessage::Event {
            run_id: run.id,
            sequence: 1,
            event: RunEvent::Started {
                native_session_id: "sessao-2".to_owned(),
            },
        })
        .await;
    daemon.recv().await;
    let session = session_of(&run).await?;
    assert_eq!(
        (session.native_session_id, session.reseed),
        (Some("sessao-2".to_owned()), false)
    );

    Ok(())
}

#[laravel::test]
async fn session_lost_requeues_the_run_unheld_and_clears_its_state(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (_daemon, run) = resuming_run(&app, &world).await?;
    let device_id = world.device.id;
    db::query!("UPDATE devices SET state = 'offline' WHERE id = {device_id}")
        .update()
        .await?;

    reject(&world.device, run.id, RejectReason::SessionLost, None).await?;

    let queued = reload(&run).await?;
    assert_eq!(queued.status, RunStatus::Queued);
    assert_eq!(queued.error, None);
    assert!(!queued.held);
    assert_eq!(queued.started_at, None);
    assert_eq!(queued.root, None);
    assert_eq!(queued.last_event_sequence, 0);
    assert!(queued.parts.0.is_empty());
    let session = session_of(&run).await?;
    assert_eq!(
        (session.native_session_id, session.reseed, session.version),
        (None, true, 1)
    );

    Ok(())
}

#[laravel::test]
async fn a_run_stopped_in_the_queue_after_session_lost_keeps_the_reseed_mark(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (_daemon, run) = resuming_run(&app, &world).await?;
    let device_id = world.device.id;
    db::query!("UPDATE devices SET state = 'offline' WHERE id = {device_id}")
        .update()
        .await?;
    reject(&world.device, run.id, RejectReason::SessionLost, None).await?;

    stop(&reload(&run).await?).await?;

    assert_eq!(reload(&run).await?.status, RunStatus::Stopped);
    let session = session_of(&run).await?;
    assert_eq!(
        (session.native_session_id, session.reseed, session.version),
        (None, true, 1)
    );

    Ok(())
}

#[laravel::test]
async fn session_lost_of_a_run_being_stopped_stops_it_and_keeps_the_session(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (mut daemon, run) = resuming_run(&app, &world).await?;
    stop(&run).await?;
    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));

    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.id,
            reason: RejectReason::SessionLost,
            detail: None,
        })
        .await;
    daemon.recv().await;

    assert_eq!(reload(&run).await?.status, RunStatus::Stopped);
    let session = session_of(&run).await?;
    assert_eq!(
        (session.native_session_id, session.reseed, session.version),
        (Some("sessao-1".to_owned()), false, 0)
    );

    Ok(())
}
