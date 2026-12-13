use crate::support;

use app::actions::device_channel::Presence;
use app::events::{AgentUpdated, RunUpdated};
use app::models::{
    Agent, AgentActivity, BudgetScope, BudgetWindow, Channel, Device, DeviceGrant, Message, Run, RunCause, RunPayload,
    RunStatus, WaitReason, window_start,
};
use app::services::workspace_stream::{StreamConnection, WorkspaceStream};
use laravel::event;
use laravel::model::update;
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use regents_protocol::channel::{DaemonMessage, LiveRun, RejectReason, ServerMessage};
use regents_protocol::run::{FinishResult, Part, PlanItem, PlanState, RunEvent, Tokens, ToolState};
use serde_json::{Value, json};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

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

/// A `Run` of `revisor` (root `/r`) that the daemon already started.
struct Live {
    world: World,
    daemon: FakeDaemon,
    agent: Agent,
    run: Run,
}

async fn live(app: &Application) -> laravel::Result<Live> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(app, &world.general, "@revisor oi").await.assert_status(201);
    let run_id = run_start_id(&mut daemon).await;
    let run = Run::find_or_fail(run_id).await?;

    Ok(Live {
        world,
        daemon,
        agent,
        run,
    })
}

async fn reload(run: &Run) -> laravel::Result<Run> {
    Run::find_or_fail(run.id).await
}

async fn event(daemon: &FakeDaemon, run: &Run, sequence: i64, event: RunEvent) {
    daemon
        .send(DaemonMessage::Event {
            run_id: run.id,
            sequence,
            event,
        })
        .await;
}

async fn ack(daemon: &mut FakeDaemon, run: &Run, sequence: i64) {
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: run.id,
            sequence
        })
    );
}

fn started() -> RunEvent {
    RunEvent::Started {
        native_session_id: "sessao".to_owned(),
    }
}

fn opened_text() -> RunEvent {
    RunEvent::PartOpened {
        index: 0,
        part: Part::Text { text: String::new() },
    }
}

fn delta(index: u32, text: &str) -> RunEvent {
    RunEvent::PartDelta {
        index,
        text: text.to_owned(),
    }
}

fn closed_text(index: u32, text: &str) -> RunEvent {
    RunEvent::PartClosed {
        index,
        part: Part::Text { text: text.to_owned() },
    }
}

fn tokens() -> Tokens {
    Tokens {
        input: 100,
        cache_write: 20,
        cache_read: 300,
        output: 50,
    }
}

fn finished(result: FinishResult, error: Option<&str>) -> RunEvent {
    RunEvent::Finished {
        result,
        exit_code: Some(0),
        error: error.map(str::to_owned),
        tokens: tokens(),
        stderr: None,
    }
}

fn finished_with_stderr(stderr: &str) -> RunEvent {
    RunEvent::Finished {
        result: FinishResult::Failed,
        exit_code: Some(1),
        error: Some("falhou".to_owned()),
        tokens: tokens(),
        stderr: Some(stderr.to_owned()),
    }
}

fn parts_of(run: &Run) -> Value {
    serde_json::to_value(&run.parts.0).expect("the parts serialize")
}

/// Waits until `check` holds: the daemon loop has no reply to wait for after some messages.
async fn until(check: impl AsyncFn() -> bool) {
    task::timeout(2.seconds(), async {
        while !check().await {
            task::sleep(20.milliseconds()).await;
        }
    })
    .await
    .expect("the server should reach the expected state within 2 s");
}

async fn stop_in_database(run: &Run) -> laravel::Result<()> {
    let mut run = reload(run).await?;
    update!(run {
        status: RunStatus::Stopped,
        cause: RunCause::Member,
        finished_at: laravel::now(),
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_completed_run_ends_with_the_projection_the_tokens_and_the_body(app: Application) -> laravel::Result<()> {
    let Live {
        world,
        mut daemon,
        agent,
        run,
    } = live(&app).await?;
    let events = event::fake();

    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, opened_text()).await;
    event(&daemon, &run, 3, delta(0, "Olá")).await;
    event(&daemon, &run, 4, closed_text(0, "Olá, mundo")).await;
    ack(&mut daemon, &run, 4).await;
    event(&daemon, &run, 5, finished(FinishResult::Completed, None)).await;
    ack(&mut daemon, &run, 5).await;

    let done = reload(&run).await?;
    assert_eq!(done.status, RunStatus::Completed);
    assert_eq!(
        (
            done.input_tokens,
            done.cache_write_tokens,
            done.cache_read_tokens,
            done.output_tokens
        ),
        (100, 20, 300, 50)
    );
    assert_eq!(
        (done.exit_code, done.stopping, done.last_event_sequence),
        (Some(0), false, 5)
    );
    assert!(done.finished_at.is_some());
    assert_eq!(
        parts_of(&done),
        json!([{ "type": "text", "text": "Olá, mundo", "open": false }])
    );
    let message = app::models::Message::find_or_fail(run.message_id).await?;
    assert_eq!(message.body, "Olá, mundo");
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == run.id
            && event.payload.status == RunStatus::Completed
            && event.payload.tokens.is_some_and(|tokens| tokens.cache_read == 300)
    });
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Idle
    });
    drop(world);

    Ok(())
}

#[laravel::test]
async fn a_failed_run_keeps_the_error_cut_to_500_characters(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;

    event(&daemon, &run, 1, finished(FinishResult::Failed, Some(&"x".repeat(600)))).await;
    ack(&mut daemon, &run, 1).await;

    let failed = reload(&run).await?;
    assert_eq!(failed.status, RunStatus::Failed);
    assert_eq!(failed.error, Some("x".repeat(500)));

    Ok(())
}

#[laravel::test]
async fn a_stopped_run_ends_as_stopped_by_a_member(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;
    let events = event::fake();

    event(&daemon, &run, 1, finished(FinishResult::Stopped, None)).await;
    ack(&mut daemon, &run, 1).await;

    let stopped = reload(&run).await?;
    assert_eq!(
        (stopped.status, stopped.cause),
        (RunStatus::Stopped, Some(RunCause::Member))
    );
    assert!(stopped.started_at.is_some());
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == run.id && event.payload.status == RunStatus::Stopped
    });

    Ok(())
}

#[laravel::test]
async fn the_parts_keep_their_order_and_finishing_closes_the_open_ones(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;
    let ran = Part::Tool {
        name: "Bash".to_owned(),
        input: json!({ "command": "ls" }),
        state: ToolState::Completed,
        output: Some("a.txt".to_owned()),
    };
    let running = Part::Tool {
        name: "Read".to_owned(),
        input: json!({ "path": "a.txt" }),
        state: ToolState::Running,
        output: None,
    };
    let plan = vec![PlanItem {
        text: "ler".to_owned(),
        state: PlanState::InProgress,
    }];

    event(&daemon, &run, 1, closed_text(0, "um")).await;
    ack(&mut daemon, &run, 1).await;
    event(
        &daemon,
        &run,
        2,
        RunEvent::PartOpened {
            index: 1,
            part: Part::Tool {
                name: "Bash".to_owned(),
                input: json!({ "command": "ls" }),
                state: ToolState::Running,
                output: None,
            },
        },
    )
    .await;
    event(&daemon, &run, 3, RunEvent::PartClosed { index: 1, part: ran }).await;
    ack(&mut daemon, &run, 3).await;
    event(&daemon, &run, 4, closed_text(2, "dois")).await;
    ack(&mut daemon, &run, 4).await;
    event(
        &daemon,
        &run,
        5,
        RunEvent::PartOpened {
            index: 3,
            part: running,
        },
    )
    .await;
    event(
        &daemon,
        &run,
        6,
        RunEvent::PartOpened {
            index: 4,
            part: Part::Plan { items: vec![] },
        },
    )
    .await;
    event(&daemon, &run, 7, RunEvent::PlanUpdated { index: 4, items: plan }).await;
    event(
        &daemon,
        &run,
        8,
        RunEvent::PartOpened {
            index: 5,
            part: Part::Reasoning { text: String::new() },
        },
    )
    .await;
    event(&daemon, &run, 9, delta(5, "pensando")).await;
    event(&daemon, &run, 10, finished(FinishResult::Completed, None)).await;
    ack(&mut daemon, &run, 10).await;

    let done = reload(&run).await?;
    assert_eq!(
        parts_of(&done),
        json!([
            { "type": "text", "text": "um", "open": false },
            { "type": "tool", "name": "Bash", "input": { "command": "ls" }, "state": "completed", "output": "a.txt", "open": false },
            { "type": "text", "text": "dois", "open": false },
            { "type": "tool", "name": "Read", "input": { "path": "a.txt" }, "state": "failed", "output": null, "open": false },
            { "type": "plan", "items": [{ "text": "ler", "state": "in_progress" }], "open": false },
            { "type": "reasoning", "text": "pensando", "open": false },
        ])
    );
    let message = app::models::Message::find_or_fail(run.message_id).await?;
    assert_eq!(message.body, "um\n\ndois");

    Ok(())
}

#[laravel::test]
async fn applying_the_same_event_twice_keeps_the_projection_and_a_hole_is_not_applied(
    app: Application,
) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;

    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, opened_text()).await;
    event(&daemon, &run, 3, closed_text(0, "a")).await;
    ack(&mut daemon, &run, 3).await;
    let once = reload(&run).await?;

    event(&daemon, &run, 3, closed_text(0, "a")).await;
    ack(&mut daemon, &run, 3).await;
    event(&daemon, &run, 2, opened_text()).await;
    ack(&mut daemon, &run, 3).await;
    assert_eq!(parts_of(&reload(&run).await?), parts_of(&once));

    event(&daemon, &run, 5, closed_text(1, "salto")).await;
    ack(&mut daemon, &run, 3).await;
    let after = reload(&run).await?;
    assert_eq!(
        parts_of(&after),
        json!([{ "type": "text", "text": "a", "open": false }])
    );
    assert_eq!(after.last_event_sequence, 3);

    Ok(())
}

#[laravel::test]
async fn an_event_of_a_terminal_run_gets_an_ack_with_its_own_number(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;
    stop_in_database(&run).await?;

    event(&daemon, &run, 7, delta(0, "tarde")).await;
    ack(&mut daemon, &run, 7).await;

    let stopped = reload(&run).await?;
    assert_eq!((stopped.status, stopped.last_event_sequence), (RunStatus::Stopped, 0));
    assert_eq!(parts_of(&stopped), json!([]));

    Ok(())
}

#[laravel::test]
async fn a_delta_not_saved_yet_is_published_but_not_acked_and_the_resend_completes_the_projection(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut tab = stream.connect(world.workspace.id, world.owner.id, vec![world.general.id]);

    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, opened_text()).await;
    event(&daemon, &run, 3, delta(0, "abc")).await;
    let seen = loop {
        let envelope = task::timeout(2.seconds(), tab.receiver.recv())
            .await
            .expect("the stream delivers the delta")
            .expect("the stream stays open");
        if envelope.kind == "run.delta" && envelope.data["sequence"] == json!(3) {
            break envelope;
        }
    };
    assert_eq!(
        seen.data,
        json!({
            "run_id": run.id,
            "message_id": run.message_id,
            "sequence": 3,
            "event": { "kind": "part.delta", "index": 0, "text": "abc" },
        })
    );
    assert_eq!(reload(&run).await?.last_event_sequence, 0);

    daemon.disconnect();
    assert!(daemon.closed().await);
    let mut again = FakeDaemon::connect(&world.device, Presence::default());
    let DaemonMessage::Hello(mut hello) = FakeDaemon::default_hello() else {
        unreachable!()
    };
    hello.runs = vec![LiveRun {
        run_id: run.id,
        last_sequence: 3,
    }];
    again.send(DaemonMessage::Hello(hello)).await;
    match again.recv().await {
        Some(ServerMessage::Welcome { runs, .. }) => assert_eq!(
            runs,
            vec![LiveRun {
                run_id: run.id,
                last_sequence: 0
            }]
        ),
        other => panic!("expected welcome, got {other:?}"),
    }

    event(&again, &run, 1, started()).await;
    event(&again, &run, 2, opened_text()).await;
    event(&again, &run, 3, delta(0, "abc")).await;
    event(&again, &run, 4, delta(0, "def")).await;
    event(&again, &run, 5, closed_text(0, "abcdef")).await;
    ack(&mut again, &run, 5).await;
    assert_eq!(
        parts_of(&reload(&run).await?),
        json!([{ "type": "text", "text": "abcdef", "open": false }])
    );

    Ok(())
}

#[laravel::test]
async fn a_dirty_projection_is_saved_and_acked_after_one_second(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;

    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, opened_text()).await;
    event(&daemon, &run, 3, delta(0, "abc")).await;
    assert_eq!(reload(&run).await?.last_event_sequence, 0);

    ack(&mut daemon, &run, 3).await;
    let saved = reload(&run).await?;
    assert_eq!(saved.last_event_sequence, 3);
    assert_eq!(
        parts_of(&saved),
        json!([{ "type": "text", "text": "abc", "open": true }])
    );

    Ok(())
}

#[laravel::test]
async fn a_finished_of_a_run_already_stopped_starts_the_next_run_with_an_overlapping_root(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let pai = world.agent("pai", "/r").await?;
    let filho = world.agent("filho", "/r/sub").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@pai @filho vão")
        .await
        .assert_status(201);
    let first = Run::find_or_fail(run_start_id(&mut daemon).await).await?;
    let second = runs_of(&filho).await?.remove(0);
    assert_eq!(first.agent_id, pai.id);
    assert_eq!(
        (second.status, second.wait_reason),
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );
    stop_in_database(&first).await?;

    event(&daemon, &first, 1, finished(FinishResult::Stopped, None)).await;
    ack(&mut daemon, &first, 1).await;

    assert_eq!(run_start_id(&mut daemon).await, second.id);
    assert_eq!(reload(&second).await?.status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn the_second_run_of_the_same_agent_starts_after_the_finished_of_the_first(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world,
        mut daemon,
        agent,
        run,
    } = live(&app).await?;
    world
        .say(&app, &world.general, "@revisor de novo")
        .await
        .assert_status(201);
    let second = runs_of(&agent).await?.remove(1);
    assert_eq!(
        (second.status, second.wait_reason),
        (RunStatus::Queued, Some(WaitReason::SessionBusy))
    );

    event(&daemon, &run, 1, finished(FinishResult::Completed, None)).await;
    ack(&mut daemon, &run, 1).await;

    assert_eq!(run_start_id(&mut daemon).await, second.id);
    assert_eq!(reload(&second).await?.status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn an_event_of_a_run_of_another_device_is_dropped_and_the_connection_goes_on(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    let other_device = Device::factory().for_(Device::user, &world.owner).create().await?;
    let other_grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &other_device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/z"])
        .create()
        .await?;
    let foreign_agent = Agent::factory()
        .for_(Agent::workspace, &world.workspace)
        .for_(Agent::device_grant, &other_grant)
        .state(|agent, _| agent.name("alheio").root("/z"))
        .create()
        .await?;
    world.enroll(&world.general, &foreign_agent).await?;
    world.say(&app, &world.general, "@alheio oi").await.assert_status(201);
    let mut foreign = runs_of(&foreign_agent).await?.remove(0);
    update!(foreign {
        status: RunStatus::Running,
    })
    .await?;

    event(&daemon, &foreign, 1, closed_text(0, "intruso")).await;
    daemon
        .send(DaemonMessage::RunRejected {
            run_id: foreign.id,
            reason: RejectReason::RootMissing,
            detail: None,
        })
        .await;
    event(&daemon, &run, 1, closed_text(0, "meu")).await;
    ack(&mut daemon, &run, 1).await;

    let untouched = reload(&foreign).await?;
    assert_eq!(
        (untouched.status, untouched.last_event_sequence),
        (RunStatus::Running, 0)
    );
    assert_eq!(parts_of(&untouched), json!([]));
    assert_eq!(untouched.error, None);

    Ok(())
}

#[laravel::test]
async fn a_rejection_for_the_root_fails_the_run_with_the_reason(app: Application) -> laravel::Result<()> {
    let cases = [
        (
            RejectReason::RootOutside,
            "a pasta está fora dos DeviceRoots do Device: /r",
        ),
        (RejectReason::RootMissing, "a pasta não existe no Device: /r"),
        (RejectReason::CliUnavailable, "o claude não está disponível no Device"),
        (RejectReason::Unknown, "o Device recusou o Run"),
    ];
    for (reason, message) in cases {
        let Live { mut daemon, run, .. } = live(&app).await?;
        let events = event::fake();

        daemon
            .send(DaemonMessage::RunRejected {
                run_id: run.id,
                reason,
                detail: None,
            })
            .await;
        event(&daemon, &run, 1, finished(FinishResult::Completed, None)).await;
        ack(&mut daemon, &run, 1).await;

        let failed = reload(&run).await?;
        assert_eq!(
            (failed.status, failed.error.as_deref()),
            (RunStatus::Failed, Some(message))
        );
        events.assert_dispatched_where::<RunUpdated>(|event| {
            event.payload.id == run.id && event.payload.status == RunStatus::Failed
        });
    }

    Ok(())
}

#[laravel::test]
async fn a_rejection_for_a_busy_root_requeues_the_run_until_another_run_of_the_device_ends(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world,
        mut daemon,
        agent,
        run,
    } = live(&app).await?;
    world.agent("outro", "/x").await?;
    let events = event::fake();

    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, closed_text(0, "lixo")).await;
    ack(&mut daemon, &run, 2).await;
    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.id,
            reason: RejectReason::RootBusy,
            detail: None,
        })
        .await;
    until(async || reload(&run).await.is_ok_and(|run| run.held)).await;
    world.say(&app, &world.general, "@outro oi").await.assert_status(201);
    let other = Run::find_or_fail(run_start_id(&mut daemon).await).await?;

    assert_ne!(other.id, run.id);
    let held = reload(&run).await?;
    assert_eq!(
        (
            held.status,
            held.wait_reason,
            held.held,
            held.root.clone(),
            held.started_at
        ),
        (RunStatus::Queued, Some(WaitReason::RootBusy), true, None, None)
    );
    assert_eq!((held.last_event_sequence, parts_of(&held)), (0, json!([])));
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == run.id && event.payload.status == RunStatus::Queued
    });
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Queued
    });

    stop_in_database(&other).await?;
    event(&daemon, &other, 1, finished(FinishResult::Stopped, None)).await;
    ack(&mut daemon, &other, 1).await;

    assert_eq!(run_start_id(&mut daemon).await, run.id);
    let restarted = reload(&run).await?;
    assert_eq!((restarted.status, restarted.held), (RunStatus::Running, false));
    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, closed_text(0, "certo")).await;
    ack(&mut daemon, &run, 2).await;
    assert_eq!(
        parts_of(&reload(&run).await?),
        json!([{ "type": "text", "text": "certo", "open": false }])
    );

    Ok(())
}

#[laravel::test]
async fn a_hello_releases_a_held_run(app: Application) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.id,
            reason: RejectReason::RootBusy,
            detail: None,
        })
        .await;
    until(async || reload(&run).await.is_ok_and(|run| run.held)).await;
    daemon.disconnect();
    assert!(daemon.closed().await);

    let mut again = daemon_of(&world).await;

    assert_eq!(run_start_id(&mut again).await, run.id);

    Ok(())
}

#[laravel::test]
async fn a_rejection_of_a_run_already_stopped_changes_nothing(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;
    stop_in_database(&run).await?;
    let before = reload(&run).await?;

    for reason in [RejectReason::RootBusy, RejectReason::RootMissing] {
        daemon
            .send(DaemonMessage::RunRejected {
                run_id: run.id,
                reason,
                detail: None,
            })
            .await;
    }
    event(&daemon, &run, 1, closed_text(0, "fim")).await;
    ack(&mut daemon, &run, 1).await;

    let after = reload(&run).await?;
    assert_eq!(
        (after.status, after.error, after.held, after.started_at),
        (RunStatus::Stopped, None, false, before.started_at)
    );

    Ok(())
}

#[laravel::test]
async fn stopping_a_running_run_with_the_device_connected_sends_run_stop_and_marks_stopping(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    let url = format!("{}/runs/{}", world.channel_url(&world.general), run.id);

    app.delete(&url)
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json_path("run.status", "running")
        .assert_json_path("run.stopping", true);

    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));
    assert!(reload(&run).await?.stopping);

    event(&daemon, &run, 1, finished(FinishResult::Stopped, None)).await;
    ack(&mut daemon, &run, 1).await;
    let stopped = reload(&run).await?;
    assert_eq!((stopped.status, stopped.stopping), (RunStatus::Stopped, false));

    Ok(())
}

#[laravel::test]
async fn stopping_a_running_run_with_the_device_disconnected_stops_it_at_once(app: Application) -> laravel::Result<()> {
    let Live {
        world,
        mut daemon,
        agent,
        run,
    } = live(&app).await?;
    daemon.disconnect();
    assert!(daemon.closed().await);
    let events = event::fake();

    app.delete(format!("{}/runs/{}", world.channel_url(&world.general), run.id))
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json_path("run.status", "stopped")
        .assert_json_path("run.cause", "member");

    let stopped = reload(&run).await?;
    assert_eq!((stopped.status, stopped.stopping), (RunStatus::Stopped, false));
    assert!(stopped.finished_at.is_some());
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        event.agent_id == agent.id && event.activity == AgentActivity::Idle
    });

    Ok(())
}

fn tab_of(stream: &WorkspaceStream, world: &World, user_id: i64, channel_id: i64) -> StreamConnection {
    stream.connect(world.workspace.id, user_id, vec![channel_id])
}

/// The `run.*` envelopes that the tab already holds, as `kind` (`run.updated` only when it carries `completed`).
fn run_kinds(tab: &mut StreamConnection) -> Vec<String> {
    let mut seen = Vec::new();
    while let Ok(envelope) = tab.receiver.try_recv() {
        let ends = envelope.kind == "run.updated" && envelope.data["status"] == json!("completed");
        if envelope.kind == "run.delta" || ends {
            seen.push(envelope.kind);
        }
    }
    seen.sort();

    seen
}

#[laravel::test]
async fn run_delta_reaches_only_the_streams_with_that_channel_open_and_run_updated_reaches_every_participant(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    let (inside, outside) = world.other_members().await?;
    let elsewhere = world.channel().await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut here = tab_of(&stream, &world, world.owner.id, world.general.id);
    let mut participant = tab_of(&stream, &world, inside.id, world.general.id);
    let mut other_channel = tab_of(&stream, &world, world.owner.id, elsewhere.id);
    let mut stranger = tab_of(&stream, &world, outside.id, world.general.id);
    let mut none_open = stream.connect(world.workspace.id, inside.id, vec![]);

    event(&daemon, &run, 1, finished(FinishResult::Completed, None)).await;
    ack(&mut daemon, &run, 1).await;
    task::sleep(300.milliseconds()).await;

    let both = vec!["run.delta".to_owned(), "run.updated".to_owned()];
    assert_eq!(run_kinds(&mut here), both);
    assert_eq!(run_kinds(&mut participant), both);
    assert_eq!(run_kinds(&mut other_channel), vec!["run.updated".to_owned()]);
    assert_eq!(run_kinds(&mut none_open), vec!["run.updated".to_owned()]);
    assert!(run_kinds(&mut stranger).is_empty());

    Ok(())
}

fn redis_down() -> Application {
    app::testing::configure()
        .with_envs([("REDIS_URL", "redis://127.0.0.1:1")])
        .create()
}

#[laravel::test(app = redis_down)]
async fn a_run_delta_that_fails_to_publish_does_not_stop_the_saving_the_ack_or_the_connection(
    app: Application,
) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;

    event(&daemon, &run, 1, started()).await;
    event(&daemon, &run, 2, opened_text()).await;
    event(&daemon, &run, 3, closed_text(0, "sem Redis")).await;
    ack(&mut daemon, &run, 3).await;
    event(&daemon, &run, 4, finished(FinishResult::Completed, None)).await;
    ack(&mut daemon, &run, 4).await;

    let done = reload(&run).await?;
    assert_eq!((done.status, done.last_event_sequence), (RunStatus::Completed, 4));
    assert_eq!(
        parts_of(&done),
        json!([{ "type": "text", "text": "sem Redis", "open": false }])
    );

    Ok(())
}

#[laravel::test]
async fn a_rejection_of_a_run_that_a_member_asked_to_stop_stops_it_instead_of_requeuing(
    app: Application,
) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    app.delete(format!("{}/runs/{}", world.channel_url(&world.general), run.id))
        .acting_as(&world.owner)
        .await
        .assert_status(200);
    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));

    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.id,
            reason: RejectReason::RootBusy,
            detail: None,
        })
        .await;

    until(async || reload(&run).await.is_ok_and(|run| run.status == RunStatus::Stopped)).await;
    let stopped = reload(&run).await?;
    assert_eq!(
        (stopped.cause, stopped.stopping, stopped.held),
        (Some(RunCause::Member), false, false)
    );

    Ok(())
}

fn usage(input: u64, cache_read: u64, output: u64) -> Tokens {
    Tokens {
        input,
        cache_write: 0,
        cache_read,
        output,
    }
}

async fn usage_updated(daemon: &FakeDaemon, run: &Run, sequence: i64, tokens: Tokens) {
    event(daemon, run, sequence, RunEvent::UsageUpdated { tokens }).await;
}

/// Waits until the server has written the tokens of the `Run`: the event has no ack before the next save.
async fn wait_for_tokens(run: &Run, input: i64) {
    until(async || reload(run).await.is_ok_and(|run| run.input_tokens == input)).await;
}

async fn set_agent_budget(agent: &Agent, tokens: i64) -> laravel::Result<()> {
    let mut agent = Agent::find_or_fail(agent.id).await?;
    update!(agent {
        budget_tokens: Some(tokens),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;

    Ok(())
}

async fn set_grant_budget(grant: &DeviceGrant, tokens: i64) -> laravel::Result<()> {
    let mut grant = DeviceGrant::find_or_fail(grant.id).await?;
    update!(grant {
        budget_tokens: Some(tokens),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;

    Ok(())
}

/// A `Run` of the `Agent` that ended with these tokens, triggered `ago` before now.
async fn past_run(live: &Live, input: i64, ago: laravel::time::Span) -> laravel::Result<Run> {
    Run::factory()
        .for_(Run::agent, &live.agent)
        .state(move |run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(input)
                .triggered_at(laravel::now().minus(ago))
        })
        .create()
        .await
}

/// Sends the usage 600, checks nothing stopped, sends 1 200 and returns the `Live` after the `run.stop`.
async fn cut_at_the_second_update(live: &mut Live, scope: BudgetScope) -> laravel::Result<()> {
    usage_updated(&live.daemon, &live.run, 1, usage(600, 0, 0)).await;
    wait_for_tokens(&live.run, 600).await;
    let under = reload(&live.run).await?;
    assert!(!under.stopping, "600 of 1 000 is under the ceiling");
    assert!(under.budget_cut.is_none());
    assert_eq!(RunPayload::new(&under, 0).budget, None);

    usage_updated(&live.daemon, &live.run, 2, usage(1_200, 0, 0)).await;
    assert_eq!(
        live.daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: live.run.id })
    );
    let cut = reload(&live.run).await?;
    assert_eq!(
        (cut.status, cut.stopping, cut.input_tokens),
        (RunStatus::Running, true, 1_200)
    );

    event(
        &live.daemon,
        &live.run,
        3,
        RunEvent::Finished {
            result: FinishResult::Stopped,
            exit_code: None,
            error: None,
            tokens: usage(1_250, 0, 40),
            stderr: None,
        },
    )
    .await;
    ack(&mut live.daemon, &live.run, 3).await;
    let stopped = reload(&live.run).await?;
    assert_eq!(
        (
            stopped.status,
            stopped.cause,
            stopped.stopping,
            stopped.input_tokens,
            stopped.output_tokens
        ),
        (RunStatus::Stopped, Some(RunCause::Budget), false, 1_250, 40)
    );

    // The numbers of the moment of the cut: the 1 250 of the end of the `Run` came after them.
    let cut = stopped.budget_cut.as_ref().expect("the cut is recorded").0.clone();
    assert_eq!(
        (cut.scope, cut.window, cut.used, cut.limit),
        (scope, BudgetWindow::Daily, 1_200, 1_000)
    );
    let payload = serde_json::to_value(RunPayload::new(&stopped, 0))?;
    assert_eq!(
        (
            &payload["budget"]["scope"],
            &payload["budget"]["window"],
            &payload["budget"]["used"],
            &payload["budget"]["limit"]
        ),
        (&json!(scope), &json!("daily"), &json!(1_200), &json!(1_000))
    );
    assert!(payload["budget"]["resets_at"].is_string());
    assert_eq!(payload["budget"]["timezone"], json!("America/Sao_Paulo"));

    Ok(())
}

#[laravel::test]
async fn an_agent_budget_cuts_the_run_on_the_first_update_that_reaches_the_ceiling(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;

    cut_at_the_second_update(&mut live, BudgetScope::Agent).await
}

#[laravel::test]
async fn a_device_grant_budget_cuts_the_run_the_same_way(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_grant_budget(&live.world.grant, 1_000).await?;

    cut_at_the_second_update(&mut live, BudgetScope::DeviceGrant).await
}

#[laravel::test]
async fn a_usage_exactly_at_the_ceiling_cuts_the_run(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_200).await?;

    usage_updated(&live.daemon, &live.run, 1, usage(1_200, 0, 0)).await;
    assert_eq!(
        live.daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: live.run.id })
    );

    Ok(())
}

#[laravel::test]
async fn a_member_stop_still_ends_as_member_without_a_budget(app: Application) -> laravel::Result<()> {
    let Live {
        world, mut daemon, run, ..
    } = live(&app).await?;
    let url = format!("{}/runs/{}", world.channel_url(&world.general), run.id);

    app.delete(&url).acting_as(&world.owner).await.assert_status(200);
    assert_eq!(daemon.recv().await, Some(ServerMessage::RunStop { run_id: run.id }));
    event(&daemon, &run, 1, finished(FinishResult::Stopped, None)).await;
    ack(&mut daemon, &run, 1).await;

    assert_eq!(reload(&run).await?.cause, Some(RunCause::Member));

    Ok(())
}

#[laravel::test]
async fn cache_read_does_not_count_against_the_budget(app: Application) -> laravel::Result<()> {
    let live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;

    usage_updated(&live.daemon, &live.run, 1, usage(100, 5_000_000, 100)).await;
    wait_for_tokens(&live.run, 100).await;

    let run = reload(&live.run).await?;
    assert_eq!((run.stopping, run.cache_read_tokens), (false, 5_000_000));

    Ok(())
}

#[laravel::test]
async fn a_run_before_the_window_does_not_count_and_one_inside_it_does(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;
    // One second before today's midnight in the timezone of the `Workspace`: the edge of the window.
    let today = window_start(BudgetWindow::Daily, laravel::now().timestamp(), "America/Sao_Paulo")?;
    Run::factory()
        .for_(Run::agent, &live.agent)
        .state(move |run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(5_000)
                .triggered_at(today.checked_sub(1.seconds()).expect("a valid instant"))
        })
        .create()
        .await?;

    usage_updated(&live.daemon, &live.run, 1, usage(600, 0, 0)).await;
    wait_for_tokens(&live.run, 600).await;
    assert!(
        !reload(&live.run).await?.stopping,
        "the Run of one second before midnight is outside today's window"
    );

    past_run(&live, 450, 1.seconds()).await?;
    usage_updated(&live.daemon, &live.run, 2, usage(600, 0, 1)).await;
    assert_eq!(
        live.daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: live.run.id })
    );

    Ok(())
}

#[laravel::test]
async fn sending_the_same_usage_twice_asks_the_daemon_to_stop_once(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;

    usage_updated(&live.daemon, &live.run, 1, usage(1_200, 0, 0)).await;
    assert_eq!(
        live.daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: live.run.id })
    );
    usage_updated(&live.daemon, &live.run, 2, usage(1_200, 0, 0)).await;
    wait_for_tokens(&live.run, 1_200).await;
    event(&live.daemon, &live.run, 3, finished(FinishResult::Stopped, None)).await;
    ack(&mut live.daemon, &live.run, 3).await;

    assert_eq!(reload(&live.run).await?.cause, Some(RunCause::Budget));

    Ok(())
}

#[laravel::test]
async fn the_cut_stops_the_queued_runs_of_the_agent_with_a_notice(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;
    let other = live.world.channel().await?;
    live.world.enroll(&other, &live.agent).await?;
    live.world
        .say(&app, &other, "@revisor e aqui?")
        .await
        .assert_status(201);
    let waiting = runs_of(&live.agent).await?.pop().expect("a second Run");
    assert_eq!(
        (waiting.status, waiting.wait_reason),
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );

    usage_updated(&live.daemon, &live.run, 1, usage(1_200, 0, 0)).await;
    assert_eq!(
        live.daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: live.run.id })
    );

    let stopped = reload(&waiting).await?;
    assert_eq!(
        (stopped.status, stopped.cause),
        (RunStatus::Stopped, Some(RunCause::Budget))
    );
    assert_eq!(
        stopped.budget_cut.map(|cut| (cut.0.used, cut.0.limit)),
        Some((1_200, 1_000))
    );
    let notices = Message::query()
        .filter(Message::channel_id.eq(other.id) & Message::member_id.is_null() & Message::agent_id.is_null())
        .get()
        .await?;
    assert_eq!(
        notices.iter().map(|notice| notice.body.as_str()).collect::<Vec<_>>(),
        ["@revisor não rodou: Budget diário esgotado (1.200 / 1.000) · volta às 00:00"]
    );

    Ok(())
}

/// A `Running` `Run` of `agent` in `channel` on the device of the `Live`, started at `started_at`.
async fn running_in(live: &Live, agent: &Agent, channel: &Channel, started_at: Timestamp) -> laravel::Result<Run> {
    let device_id = live.world.device.id;
    // A started `Run` keeps the `DeviceGrant` it started on.
    let grant_id = agent.device_grant_id;
    Run::factory()
        .for_(Run::agent, agent)
        .for_(Run::channel, channel)
        .state(move |run, _| {
            run.status(RunStatus::Running)
                .device_id(Some(device_id))
                .device_grant_id(grant_id)
                .triggered_at(started_at)
                .started_at(started_at)
        })
        .create()
        .await
}

async fn stop_ids(daemon: &mut FakeDaemon, count: usize) -> Vec<i64> {
    let mut ids = Vec::new();
    for _ in 0..count {
        match daemon.recv().await {
            Some(ServerMessage::RunStop { run_id }) => ids.push(run_id),
            other => panic!("expected run.stop, got {other:?}"),
        }
    }
    ids.sort_unstable();

    ids
}

async fn assert_budget_cut(runs: &[&Run]) -> laravel::Result<()> {
    for run in runs {
        let cut = reload(run).await?;
        assert_eq!(
            (cut.stopping, cut.cause),
            (true, Some(RunCause::Budget)),
            "Run {}",
            run.id
        );
    }

    Ok(())
}

#[laravel::test]
async fn the_agent_cut_stops_its_other_running_run_of_the_window(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;
    let other = live.world.channel().await?;
    let parallel = running_in(&live, &live.agent, &other, laravel::now().timestamp()).await?;

    usage_updated(&live.daemon, &live.run, 1, usage(1_200, 0, 0)).await;

    let mut expected = vec![live.run.id, parallel.id];
    expected.sort_unstable();
    assert_eq!(stop_ids(&mut live.daemon, 2).await, expected);
    assert_budget_cut(&[&live.run, &parallel]).await?;
    assert_eq!(
        reload(&parallel).await?.budget_cut.map(|cut| (cut.0.used, cut.0.limit)),
        Some((1_200, 1_000))
    );

    Ok(())
}

#[laravel::test]
async fn the_grant_cut_stops_the_running_runs_of_every_agent_of_the_grant(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_grant_budget(&live.world.grant, 1_000).await?;
    let sibling = live.world.agent("irmao", "/r/irmao").await?;
    let other = live.world.channel().await?;
    let parallel = running_in(&live, &sibling, &other, laravel::now().timestamp()).await?;

    usage_updated(&live.daemon, &live.run, 1, usage(1_200, 0, 0)).await;

    let mut expected = vec![live.run.id, parallel.id];
    expected.sort_unstable();
    assert_eq!(stop_ids(&mut live.daemon, 2).await, expected);
    assert_budget_cut(&[&live.run, &parallel]).await?;

    Ok(())
}

#[laravel::test]
async fn a_run_of_the_previous_window_keeps_running(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    set_agent_budget(&live.agent, 1_000).await?;
    let other = live.world.channel().await?;
    let today = window_start(BudgetWindow::Daily, laravel::now().timestamp(), "America/Sao_Paulo")?;
    let yesterday = today.checked_sub(1.hours()).expect("a valid instant");
    let old = running_in(&live, &live.agent, &other, yesterday).await?;

    usage_updated(&live.daemon, &live.run, 1, usage(1_200, 0, 0)).await;

    assert_eq!(stop_ids(&mut live.daemon, 1).await, [live.run.id]);
    assert_budget_cut(&[&live.run]).await?;
    let kept = reload(&old).await?;
    assert_eq!(
        (kept.status, kept.stopping, kept.cause),
        (RunStatus::Running, false, None)
    );

    Ok(())
}

#[laravel::test]
async fn a_finished_keeps_the_last_8_kb_of_its_stderr_cut_at_a_character(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;
    let stderr = format!("{}FIM", "ç".repeat(6000));

    event(&daemon, &run, 1, finished_with_stderr(&stderr)).await;
    ack(&mut daemon, &run, 1).await;

    let kept = reload(&run).await?.stderr.expect("o fim do stderr fica no Run");
    assert!(kept.len() <= 8192, "{} bytes", kept.len());
    assert!(kept.len() > 8000, "{} bytes", kept.len());
    assert!(kept.ends_with("FIM"));

    Ok(())
}

#[laravel::test]
async fn a_run_whose_reply_was_deleted_keeps_no_error_and_no_stderr(app: Application) -> laravel::Result<()> {
    for ended in [true, false] {
        let Live {
            world, mut daemon, run, ..
        } = live(&app).await?;
        if ended {
            event(&daemon, &run, 1, finished_with_stderr("cópia da resposta")).await;
            ack(&mut daemon, &run, 1).await;
            assert!(reload(&run).await?.stderr.is_some());
        }

        app.delete(format!(
            "{}/messages/{}",
            world.channel_url(&world.general),
            run.message_id
        ))
        .acting_as(&world.owner)
        .await
        .assert_ok();
        if !ended {
            event(&daemon, &run, 1, finished_with_stderr("cópia da resposta")).await;
            ack(&mut daemon, &run, 1).await;
        }

        let run = reload(&run).await?;
        assert_eq!((run.status, run.error, run.stderr), (RunStatus::Failed, None, None));
    }

    Ok(())
}

#[laravel::test]
async fn a_finished_without_stderr_from_an_older_daemon_leaves_it_empty(app: Application) -> laravel::Result<()> {
    let Live { mut daemon, run, .. } = live(&app).await?;

    event(&daemon, &run, 1, finished(FinishResult::Failed, Some("falhou"))).await;
    ack(&mut daemon, &run, 1).await;

    assert_eq!(reload(&run).await?.stderr, None);

    Ok(())
}

#[laravel::test]
async fn a_run_keeps_the_model_it_started_with_when_the_agent_changes_later(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("revisor", "/r").await?;
    update!(agent {
        model: Some("modelo-antigo".to_owned())
    })
    .await?;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let run_id = match daemon.recv().await {
        Some(ServerMessage::RunStart { run_id, model, .. }) => {
            assert_eq!(model.as_deref(), Some("modelo-antigo"));
            run_id
        }
        other => panic!("expected run.start, got {other:?}"),
    };
    assert_eq!(Run::find_or_fail(run_id).await?.model.as_deref(), Some("modelo-antigo"));

    update!(agent {
        name: "renomeado".to_owned(),
        model: Some("modelo-novo".to_owned()),
    })
    .await?;

    let run = Run::find_or_fail(run_id).await?;
    assert_eq!(run.model.as_deref(), Some("modelo-antigo"));
    assert_eq!(run.agent_name, "revisor");

    Ok(())
}
