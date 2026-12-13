use crate::support;

use app::actions::agent_memory;
use app::actions::agents::{AgentChanges, update_agent};
use app::actions::device_channel::Presence;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::wiki::{self, Draft, Writer};
use app::models::{Agent, AgentCli, AgentSession, Channel, Message, Run, RunPayload, RunStatus, SessionStart};
use app::services::workspace_stream::{StreamConnection, WorkspaceStream};
use laravel::model::{create, update};
use laravel::task;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

struct Start {
    run_id: i64,
    native_session_id: Option<String>,
    input: String,
}

async fn daemon_of(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

async fn start(daemon: &mut FakeDaemon) -> Start {
    match daemon.recv().await {
        Some(ServerMessage::RunStart {
            run_id,
            native_session_id,
            input,
            ..
        }) => Start {
            run_id,
            native_session_id,
            input,
        },
        other => panic!("expected run.start, got {other:?}"),
    }
}

async fn event(daemon: &mut FakeDaemon, run_id: i64, sequence: i64, event: RunEvent) {
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence,
            event,
        })
        .await;
}

fn started(native_session_id: &str) -> RunEvent {
    RunEvent::Started {
        native_session_id: native_session_id.to_owned(),
    }
}

fn completed() -> RunEvent {
    RunEvent::Finished {
        result: FinishResult::Completed,
        exit_code: Some(0),
        error: None,
        tokens: Tokens {
            input: 1,
            cache_write: 1,
            cache_read: 1,
            output: 1,
        },
        stderr: None,
    }
}

/// The daemon starts the `Run` it received with `native_session_id` and finishes it. Returns the start.
async fn run_to_the_end(daemon: &mut FakeDaemon, native_session_id: &str) -> Start {
    let start = start(daemon).await;
    finish(daemon, start.run_id, native_session_id).await;

    start
}

async fn finish(daemon: &mut FakeDaemon, run_id: i64, native_session_id: &str) {
    event(daemon, run_id, 1, started(native_session_id)).await;
    event(daemon, run_id, 2, completed()).await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence: 2 }));
}

async fn until(check: impl AsyncFn() -> bool) {
    task::timeout(2.seconds(), async {
        while !check().await {
            task::sleep(20.milliseconds()).await;
        }
    })
    .await
    .expect("the server should reach the expected state within 2 s");
}

fn session_url(world: &World, conversation: &Channel, agent: &Agent) -> String {
    format!("{}/agents/{}/session", world.channel_url(conversation), agent.id)
}

async fn reset(app: &Application, world: &World, conversation: &Channel, agent: &Agent) -> TestResponse {
    app.delete(session_url(world, conversation, agent))
        .acting_as(&world.owner)
        .await
}

async fn session_in(agent: &Agent, conversation: &Channel) -> laravel::Result<AgentSession> {
    AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(conversation.id))
        .first_or_fail()
        .await
}

async fn run(run_id: i64) -> laravel::Result<Run> {
    Run::find_or_fail(run_id).await
}

fn changes_of(agent: &Agent, root: &str) -> AgentChanges {
    AgentChanges {
        name: agent.name.clone(),
        description: agent.description.clone(),
        model: agent.model.clone(),
        kit: agent.kit(),
        root: root.to_owned(),
        autonomy: agent.autonomy,
        cli: None,
    }
}

/// Everything the tab receives, once the publishes after the commit have settled.
async fn drain(connection: &mut StreamConnection) -> Vec<(String, serde_json::Value)> {
    task::sleep(300.milliseconds()).await;
    let mut received = Vec::new();
    while let Ok(envelope) = connection.receiver.try_recv() {
        received.push((envelope.kind, envelope.data));
    }

    received
}

#[laravel::test]
async fn resetting_starts_the_next_run_fresh_with_only_the_trigger(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    world
        .say(&app, &world.general, "conversa de antes do reinício")
        .await
        .assert_status(201);

    reset(&app, &world, &world.general, &agent).await.assert_status(204);
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    assert_eq!(second.native_session_id, None);
    assert!(!second.input.contains("Earlier"), "input: {}", second.input);
    assert!(!second.input.contains("conversa de antes do reinício"));
    assert!(second.input.contains("@revisor segunda"));
    let saved = run(second.run_id).await?;
    assert_eq!(saved.session_start, Some(SessionStart::Fresh));
    assert!(!saved.first_in_session);
    let session = session_in(&agent, &world.general).await?;
    assert!(session.has_started);
    assert!(!session.reseed);

    Ok(())
}

#[laravel::test]
async fn the_first_run_of_a_session_is_the_first_in_it_and_the_next_one_resumes(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);

    let first = run_to_the_end(&mut daemon, "sessao-1").await;
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    let first = run(first.run_id).await?;
    assert_eq!(
        (first.session_start, first.first_in_session),
        (Some(SessionStart::Fresh), true)
    );
    assert_eq!(second.native_session_id.as_deref(), Some("sessao-1"));
    let second = run(second.run_id).await?;
    assert_eq!(
        (
            second.session_start,
            second.first_in_session,
            second.resumed_session_id.as_deref()
        ),
        (Some(SessionStart::Resumed), false, Some("sessao-1"))
    );
    assert_eq!(first.session_version, Some(0));
    assert!(session_in(&agent, &world.general).await?.has_started);

    Ok(())
}

#[laravel::test]
async fn a_queued_run_of_the_session_resumes_the_native_session_of_the_run_that_was_running(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    let first = start(&mut daemon).await;
    event(&mut daemon, first.run_id, 1, started("sessao-1")).await;
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    let second = support::world::runs_of(&agent).await?.remove(1);
    assert_eq!(second.wait_reason, Some(app::models::WaitReason::SessionBusy));
    assert_eq!(second.resumed_session_id, None);

    event(&mut daemon, first.run_id, 2, completed()).await;

    loop {
        match daemon.recv().await {
            Some(ServerMessage::RunStart {
                run_id,
                native_session_id,
                ..
            }) => {
                assert_eq!((run_id, native_session_id.as_deref()), (second.id, Some("sessao-1")));
                break;
            }
            Some(_) => {}
            None => panic!("expected run.start for the queued Run"),
        }
    }

    Ok(())
}

#[laravel::test]
async fn started_with_another_id_than_the_resumed_one_records_fresh_and_the_same_id_records_resumed(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    agent_memory::write(agent.id, "Prefiro respostas curtas.", 0, Writer::Agent(agent.id))
        .await?
        .unwrap();
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;

    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    let same = run_to_the_end(&mut daemon, "sessao-1").await;
    world
        .say(&app, &world.general, "@revisor tres")
        .await
        .assert_status(201);
    let other = run_to_the_end(&mut daemon, "sessao-nova").await;

    assert_eq!(run(same.run_id).await?.session_start, Some(SessionStart::Resumed));
    let other = run(other.run_id).await?;
    assert_eq!(
        (other.session_start, other.first_in_session),
        (Some(SessionStart::Fresh), false)
    );
    // The new session never got the memory: the next `Run` brings it.
    assert_eq!(session_in(&agent, &world.general).await?.memory_revision, None);

    Ok(())
}

#[laravel::test]
async fn started_publishes_run_updated_with_the_start_of_the_native_session(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(world.workspace.id, world.owner.id, vec![]);

    let second = start(&mut daemon).await;
    drain(&mut connection).await;
    event(&mut daemon, second.run_id, 1, started("sessao-nova")).await;
    let received = drain(&mut connection).await;

    let updates: Vec<_> = received
        .iter()
        .filter(|(kind, data)| kind == "run.updated" && data["id"] == second.run_id)
        .collect();
    let last = updates.last().expect("a run.updated after started");
    assert_eq!(last.1["session_start"], json!("fresh"));
    assert_eq!(last.1["first_in_session"], json!(false));

    Ok(())
}

#[laravel::test]
async fn resetting_a_session_that_never_started_makes_its_first_run_first_in_the_session(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    create!(AgentSession {
        agent_id: agent.id,
        channel_id: world.general.id,
    })
    .await?;

    reset(&app, &world, &world.general, &agent).await.assert_status(204);
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let first = start(&mut daemon).await;

    let saved = run(first.run_id).await?;
    assert_eq!(
        (saved.session_start, saved.first_in_session),
        (Some(SessionStart::Fresh), true)
    );

    Ok(())
}

#[laravel::test]
async fn resetting_with_a_running_run_answers_409_and_changes_nothing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    let running = start(&mut daemon).await;
    assert_eq!(run(running.run_id).await?.status, RunStatus::Running);
    let before = session_in(&agent, &world.general).await?;

    let response = reset(&app, &world, &world.general, &agent).await;

    response.assert_status(409);
    assert_eq!(
        response.json()["error"],
        json!("Pare o Run de @revisor antes de reiniciar")
    );
    let after = session_in(&agent, &world.general).await?;
    assert_eq!(
        (after.native_session_id, after.version),
        (before.native_session_id, before.version)
    );

    Ok(())
}

#[laravel::test]
async fn resetting_without_a_session_a_stranger_or_a_thread_answers_404(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;

    let missing = reset(&app, &world, &world.general, &agent).await;
    missing.assert_status(404);
    assert_eq!(
        missing.json()["error"],
        json!("Não há Session de @revisor nesta conversa")
    );

    let message = world.say(&app, &world.general, "raiz").await;
    message.assert_status(201);
    let parent = Message::find_or_fail(message.json()["message"]["id"].as_i64().expect("an id")).await?;
    app.post(format!(
        "{}/messages/{}/replies",
        world.channel_url(&world.general),
        parent.id
    ))
    .acting_as(&world.owner)
    .json(json!({ "body": "resposta", "client_id": laravel::str::uuid() }))
    .await
    .assert_status(201);
    let thread = Channel::query()
        .filter(Channel::parent_message_id.eq(parent.id))
        .first_or_fail()
        .await?;
    create!(AgentSession {
        agent_id: agent.id,
        channel_id: thread.id,
    })
    .await?;
    reset(&app, &world, &thread, &agent).await.assert_status(404);
    assert_eq!(session_in(&agent, &thread).await?.version, 0);

    create!(AgentSession {
        agent_id: agent.id,
        channel_id: world.general.id,
    })
    .await?;
    let (_, outsider) = world.other_members().await?;
    app.delete(session_url(&world, &world.general, &agent))
        .acting_as(&outsider)
        .await
        .assert_status(404);
    assert_eq!(session_in(&agent, &world.general).await?.version, 0);

    Ok(())
}

#[laravel::test]
async fn resetting_twice_answers_204_both_times_and_the_next_run_is_still_fresh(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;

    reset(&app, &world, &world.general, &agent).await.assert_status(204);
    reset(&app, &world, &world.general, &agent).await.assert_status(204);
    world
        .say(&app, &world.general, "@revisor dois")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    let session = session_in(&agent, &world.general).await?;
    assert_eq!(
        (session.version, session.native_session_id, session.reseed),
        (2, None, false)
    );
    assert_eq!(second.native_session_id, None);
    assert!(!second.input.contains("Earlier"));

    Ok(())
}

#[laravel::test]
async fn resetting_a_direct_message_with_an_agent_works_from_the_direct_message(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent.clone())).await?;
    world.say(&app, &direct, "oi").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-dm").await;

    reset(&app, &world, &direct, &agent).await.assert_status(204);
    world.say(&app, &direct, "de novo").await.assert_status(201);
    let second = start(&mut daemon).await;

    assert_eq!(second.native_session_id, None);
    assert_eq!(run(second.run_id).await?.session_start, Some(SessionStart::Fresh));

    Ok(())
}

#[laravel::test]
async fn session_reset_reaches_only_the_participants_of_the_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    let (inside, outside) = world.other_members().await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut ana = stream.connect(world.workspace.id, world.owner.id, vec![]);
    let mut inside_tab = stream.connect(world.workspace.id, inside.id, vec![]);
    let mut outside_tab = stream.connect(world.workspace.id, outside.id, vec![]);
    drain(&mut ana).await;

    reset(&app, &world, &world.general, &agent).await.assert_status(204);

    let received = drain(&mut ana).await;
    let resets: Vec<_> = received.iter().filter(|(kind, _)| kind == "session.reset").collect();
    assert_eq!(resets.len(), 1);
    assert_eq!(resets[0].1["agent_id"], json!(agent.id));
    assert_eq!(resets[0].1["conversation_id"], json!(world.general.id));
    assert_eq!(resets[0].1["member_name"], json!("Ana"));
    assert!(resets[0].1["at"].is_string());
    let kinds =
        |received: Vec<(String, serde_json::Value)>| received.into_iter().map(|(kind, _)| kind).collect::<Vec<_>>();
    assert!(kinds(drain(&mut inside_tab).await).contains(&"session.reset".to_owned()));
    assert!(!kinds(drain(&mut outside_tab).await).contains(&"session.reset".to_owned()));

    Ok(())
}

#[laravel::test]
async fn changing_the_root_reseeds_each_session_with_an_id_and_leaves_the_one_without(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;
    let without_id = create!(AgentSession {
        agent_id: agent.id,
        channel_id: other.id,
    })
    .await?;

    update_agent(&world.owner, &agent, changes_of(&agent, "/r/novo"))
        .await
        .expect("the edit is valid");

    let with_id = session_in(&agent, &world.general).await?;
    assert_eq!(
        (with_id.native_session_id.clone(), with_id.reseed, with_id.version),
        (None, true, 1)
    );
    let without_id = AgentSession::find_or_fail(without_id.id).await?;
    assert_eq!((without_id.reseed, without_id.version), (false, 1));

    world
        .say(&app, &world.general, "@revisor depois da troca")
        .await
        .assert_status(201);
    let reseeded = start(&mut daemon).await;
    world.say(&app, &other, "@revisor aqui").await.assert_status(201);
    finish(&mut daemon, reseeded.run_id, "sessao-geral-2").await;
    let fresh = start(&mut daemon).await;

    assert_eq!(reseeded.native_session_id, None);
    assert!(
        reseeded
            .input
            .contains("## Earlier conversation (your previous session was lost; this is its history)"),
        "input: {}",
        reseeded.input
    );
    assert!(reseeded.input.contains("@revisor primeira"));
    let reseeded = run(reseeded.run_id).await?;
    assert_eq!(
        (reseeded.session_start, reseeded.first_in_session),
        (Some(SessionStart::Reseeded), false)
    );
    assert!(!fresh.input.contains("Earlier conversation"));
    assert_eq!(fresh.native_session_id, None);
    let fresh = run(fresh.run_id).await?;
    assert_eq!(
        (fresh.session_start, fresh.first_in_session),
        (Some(SessionStart::Fresh), true)
    );

    Ok(())
}

#[laravel::test]
async fn changing_the_cli_drops_the_model_of_the_old_cli_unless_a_new_one_comes(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let _daemon = daemon_of(&world).await;
    let haiku = update_agent(
        &world.owner,
        &agent,
        AgentChanges {
            model: Some("haiku".to_owned()),
            ..changes_of(&agent, "/r")
        },
    )
    .await
    .expect("a model on the same CLI");
    assert_eq!(haiku.model.as_deref(), Some("haiku"));

    let codex = update_agent(
        &world.owner,
        &haiku,
        AgentChanges {
            cli: Some(AgentCli::Codex),
            ..changes_of(&haiku, "/r")
        },
    )
    .await
    .expect("codex is ready");
    assert_eq!((codex.cli, codex.model), (AgentCli::Codex, None));

    let claude = update_agent(
        &world.owner,
        &agent,
        AgentChanges {
            cli: Some(AgentCli::Claude),
            model: Some("opus".to_owned()),
            ..changes_of(&agent, "/r")
        },
    )
    .await
    .expect("claude is ready");
    assert_eq!(claude.model.as_deref(), Some("opus"));

    Ok(())
}

#[laravel::test]
async fn changing_the_cli_reseeds_the_session_and_the_next_run_starts_on_the_new_cli(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-claude").await;

    let refused = update_agent(
        &world.owner,
        &agent,
        AgentChanges {
            cli: Some(AgentCli::Agy),
            ..changes_of(&agent, "/r")
        },
    )
    .await
    .expect_err("the agy of the fake daemon is not installed");
    assert_eq!(refused.to_string(), "O agy não está instalado no Device.");
    assert_eq!(session_in(&agent, &world.general).await?.version, 0);

    let changed = update_agent(
        &world.owner,
        &agent,
        AgentChanges {
            cli: Some(AgentCli::Codex),
            ..changes_of(&agent, "/r")
        },
    )
    .await
    .expect("codex is ready");
    assert_eq!(changed.cli, AgentCli::Codex);
    let session = session_in(&agent, &world.general).await?;
    assert_eq!(
        (session.native_session_id, session.reseed, session.version),
        (None, true, 1)
    );

    world
        .say(&app, &world.general, "@revisor depois da troca")
        .await
        .assert_status(201);
    match daemon.recv().await {
        Some(ServerMessage::RunStart {
            cli,
            native_session_id,
            input,
            ..
        }) => {
            assert_eq!(cli, "codex");
            assert_eq!(native_session_id, None);
            assert!(input.contains("@revisor primeira"), "input: {input}");
        }
        other => panic!("expected run.start, got {other:?}"),
    }

    Ok(())
}

#[laravel::test]
async fn a_run_queued_before_a_cli_change_runs_and_is_shown_on_the_new_cli(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let first = start(&mut daemon).await;
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    until(async || runs_of(&agent).await.unwrap().len() == 2).await;

    update_agent(
        &world.owner,
        &agent,
        AgentChanges {
            cli: Some(AgentCli::Codex),
            ..changes_of(&agent, "/r")
        },
    )
    .await
    .expect("codex is ready");
    finish(&mut daemon, first.run_id, "sessao-claude").await;
    match daemon.recv().await {
        Some(ServerMessage::RunStart { cli, .. }) => assert_eq!(cli, "codex"),
        other => panic!("expected run.start, got {other:?}"),
    }

    let runs = runs_of(&agent).await?;
    let shown: Vec<_> = runs.iter().map(|run| RunPayload::new(run, 0).cli).collect();
    assert_eq!(shown, [AgentCli::Claude, AgentCli::Codex]);

    Ok(())
}

#[laravel::test]
async fn a_started_of_a_run_that_began_before_a_root_change_keeps_the_new_session_state(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let old = start(&mut daemon).await;
    update_agent(&world.owner, &agent, changes_of(&agent, "/r/novo"))
        .await
        .expect("the edit is valid");

    event(&mut daemon, old.run_id, 1, started("sessao-antiga")).await;
    event(&mut daemon, old.run_id, 2, completed()).await;
    daemon.recv().await.expect("an ack");

    let session = session_in(&agent, &world.general).await?;
    assert_eq!(
        (session.native_session_id, session.reseed, session.version),
        (None, true, 1)
    );
    assert_eq!(run(old.run_id).await?.session_version, Some(0));

    Ok(())
}

#[laravel::test]
async fn a_started_of_a_run_that_began_before_a_newer_session_version_does_not_write_the_session(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor um").await.assert_status(201);
    let old = start(&mut daemon).await;
    let mut session = session_in(&agent, &world.general).await?;
    update!(session { version: 1 }).await?;

    event(&mut daemon, old.run_id, 1, started("sessao-antiga")).await;
    until(async || {
        session_in(&agent, &world.general)
            .await
            .is_ok_and(|session| session.has_started)
    })
    .await;

    let session = session_in(&agent, &world.general).await?;
    assert_eq!((session.native_session_id, session.last_sequence), (None, 0));
    assert!(session.has_started);

    Ok(())
}

#[laravel::test]
async fn a_session_without_id_that_passes_a_root_change_has_its_first_run_first_in_the_session(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    create!(AgentSession {
        agent_id: agent.id,
        channel_id: world.general.id,
    })
    .await?;

    update_agent(&world.owner, &agent, changes_of(&agent, "/r/novo"))
        .await
        .expect("the edit is valid");
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let first = start(&mut daemon).await;

    assert!(!first.input.contains("Earlier conversation"));
    let saved = run(first.run_id).await?;
    assert_eq!(
        (saved.session_start, saved.first_in_session),
        (Some(SessionStart::Fresh), true)
    );

    Ok(())
}

#[laravel::test]
async fn the_same_agent_mentioned_in_the_root_and_in_a_thread_has_two_sessions_and_two_queued_runs(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let root = world.say(&app, &world.general, "raiz").await;
    root.assert_status(201);
    let parent = root.json()["message"]["id"].as_i64().expect("an id");

    world
        .say(&app, &world.general, "@revisor na raiz")
        .await
        .assert_status(201);
    app.post(format!(
        "{}/messages/{parent}/replies",
        world.channel_url(&world.general)
    ))
    .acting_as(&world.owner)
    .json(json!({ "body": "@revisor na thread", "client_id": laravel::str::uuid() }))
    .await
    .assert_status(201);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|run| run.status == RunStatus::Queued));
    assert_ne!(runs[0].channel_id, runs[1].channel_id);
    assert!(runs[0].triggered_at <= runs[1].triggered_at);
    let sessions = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id))
        .count()
        .await?;
    assert_eq!(sessions, 2);

    Ok(())
}

#[laravel::test]
async fn the_conversation_props_list_the_agents_with_a_session_in_the_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let other = world.agent("planejador", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let url = world.channel_url(&world.general);

    app.get(&url)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("conversation.session_agent_ids", 0);

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    let elsewhere = world.channel().await?;
    world.enroll(&elsewhere, &other).await?;
    world.say(&app, &elsewhere, "@planejador oi").await.assert_status(201);

    app.get(&url)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("conversation.session_agent_ids", 1)
        .equals("conversation.session_agent_ids.0", agent.id);

    Ok(())
}

/// What the CLI and the daemon do between the lost resume of the second `Run` and its end.
#[derive(Clone, Copy, PartialEq)]
enum AfterTheLoss {
    Nothing,
    MemoryWrite,
    StartedAgain,
}

/// An `Agent` with a memory and a `Wiki` page, whose second `Run` asked to resume `sessao-1` and got `sessao-nova`.
async fn lose_the_resume(app: &Application, after: AfterTheLoss) -> laravel::Result<(World, FakeDaemon)> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let page = Draft {
        title: "Reembolso",
        summary: "Prazo de 14 dias",
        content: "texto",
    };
    wiki::write(world.workspace.id, None, &page, None, Writer::Member(world.member.id))
        .await?
        .unwrap();
    agent_memory::write(agent.id, "Prefiro respostas curtas.", 0, Writer::Agent(agent.id))
        .await?
        .unwrap();
    let mut daemon = daemon_of(&world).await;
    world.say(app, &world.general, "@revisor um").await.assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    world.say(app, &world.general, "@revisor dois").await.assert_status(201);
    let run_id = start(&mut daemon).await.run_id;

    event(&mut daemon, run_id, 1, started("sessao-nova")).await;
    let mut sequence = 2;
    match after {
        AfterTheLoss::Nothing => {}
        AfterTheLoss::MemoryWrite => {
            daemon
                .send(DaemonMessage::McpRequest {
                    run_id,
                    request_id: 1,
                    method: "tools/call".to_owned(),
                    params: json!({
                        "name": "memory_write",
                        "arguments": { "content": "Prefiro respostas longas.", "base_revision": 1 },
                    }),
                })
                .await;
            while !matches!(
                daemon.recv().await.expect("an mcp.response"),
                ServerMessage::McpResponse { .. }
            ) {}
        }
        AfterTheLoss::StartedAgain => {
            event(&mut daemon, run_id, sequence, started("sessao-nova")).await;
            sequence += 1;
        }
    }
    event(&mut daemon, run_id, sequence, completed()).await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence }));

    Ok((world, daemon))
}

async fn the_run_after_a_lost_resume_brings_the_context_once(
    app: &Application,
    after: AfterTheLoss,
) -> laravel::Result<()> {
    let (world, mut daemon) = lose_the_resume(app, after).await?;

    world.say(app, &world.general, "@revisor tres").await.assert_status(201);
    let third = run_to_the_end(&mut daemon, "sessao-nova").await;
    world
        .say(app, &world.general, "@revisor quatro")
        .await
        .assert_status(201);
    let fourth = start(&mut daemon).await;

    assert!(third.input.contains("## Wiki"), "input: {}", third.input);
    assert!(
        third.input.contains("## Your memory (revision"),
        "input: {}",
        third.input
    );
    assert_eq!(fourth.native_session_id.as_deref(), Some("sessao-nova"));
    assert!(!fourth.input.contains("## Wiki"), "input: {}", fourth.input);

    Ok(())
}

#[laravel::test]
async fn the_run_after_a_lost_resume_brings_the_wiki_and_the_memory(app: Application) -> laravel::Result<()> {
    the_run_after_a_lost_resume_brings_the_context_once(&app, AfterTheLoss::Nothing).await
}

#[laravel::test]
async fn a_memory_write_in_the_run_that_lost_the_resume_does_not_clear_the_mark(
    app: Application,
) -> laravel::Result<()> {
    the_run_after_a_lost_resume_brings_the_context_once(&app, AfterTheLoss::MemoryWrite).await
}

#[laravel::test]
async fn a_repeated_started_of_the_run_that_lost_the_resume_does_not_clear_the_mark(
    app: Application,
) -> laravel::Result<()> {
    the_run_after_a_lost_resume_brings_the_context_once(&app, AfterTheLoss::StartedAgain).await
}

#[laravel::test]
async fn a_run_that_ends_before_started_keeps_the_mark_of_the_lost_resume(app: Application) -> laravel::Result<()> {
    // With the memory written, only the mark still says the session never got the `Wiki`.
    let (world, mut daemon) = lose_the_resume(&app, AfterTheLoss::MemoryWrite).await?;
    world
        .say(&app, &world.general, "@revisor tres")
        .await
        .assert_status(201);
    let run_id = start(&mut daemon).await.run_id;
    event(&mut daemon, run_id, 1, completed()).await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence: 1 }));

    world
        .say(&app, &world.general, "@revisor quatro")
        .await
        .assert_status(201);
    let fourth = start(&mut daemon).await;

    assert!(fourth.input.contains("## Wiki"), "input: {}", fourth.input);

    Ok(())
}
