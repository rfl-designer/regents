use crate::support;

use app::actions::agent_instructions;
use app::actions::agent_memory;
use app::actions::agent_sessions::reset_session;
use app::actions::agents::{AgentChanges, update_agent};
use app::actions::channel_agents::{add_agent, remove_agent};
use app::actions::device_channel::Presence;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::runs::stop;
use app::actions::wiki::{self, Draft, Writer};
use app::models::{Agent, AgentSession, Message, Run, RunStatus};
use app::models::{Member, MemberRole, User};
use laravel::model::update;
use laravel::task;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, RejectReason, ServerMessage};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use serde_json::json;
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

const EARLIER: &str = "## Earlier messages in #geral\n";
const TRIGGERS: &str = "## Messages that mention you";

struct Start {
    run_id: i64,
    native_session_id: Option<String>,
    input: String,
}

impl Start {
    /// The lines of the "Earlier messages" section that are message bodies, in order.
    fn earlier_bodies(&self) -> Vec<&str> {
        let Some((_, rest)) = self.input.split_once(EARLIER) else {
            return Vec::new();
        };
        let section = rest.split_once(TRIGGERS).map_or(rest, |(section, _)| section);

        section
            .lines()
            .filter(|line| !line.is_empty() && !line.starts_with("### ") && !line.starts_with('('))
            .collect()
    }

    fn headers(&self) -> Vec<&str> {
        self.input.lines().filter(|line| line.starts_with("### ")).collect()
    }

    fn omitted(&self) -> Option<&str> {
        self.input
            .lines()
            .find(|line| line.ends_with("older messages were omitted.)"))
    }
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

async fn ack(daemon: &mut FakeDaemon, run_id: i64, sequence: i64) {
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence }));
}

fn started(native_session_id: &str) -> RunEvent {
    RunEvent::Started {
        native_session_id: native_session_id.to_owned(),
    }
}

fn closed_text(text: &str) -> RunEvent {
    RunEvent::PartClosed {
        index: 0,
        part: Part::Text { text: text.to_owned() },
    }
}

fn finished(result: FinishResult) -> RunEvent {
    RunEvent::Finished {
        result,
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

/// The daemon starts, runs and finishes the `Run` it just received. Returns its start.
async fn run_to_the_end(daemon: &mut FakeDaemon, native_session_id: &str) -> Start {
    let start = start(daemon).await;
    event(daemon, start.run_id, 1, started(native_session_id)).await;
    event(daemon, start.run_id, 2, closed_text("resposta do agent")).await;
    ack(daemon, start.run_id, 2).await;
    event(daemon, start.run_id, 3, finished(FinishResult::Completed)).await;
    ack(daemon, start.run_id, 3).await;

    start
}

async fn say_all(world: &World, app: &Application, bodies: impl IntoIterator<Item = String>) {
    for body in bodies {
        world.say(app, &world.general, &body).await.assert_status(201);
    }
}

fn numbered(range: std::ops::RangeInclusive<u32>) -> Vec<String> {
    range.map(|number| format!("m{number}")).collect()
}

async fn session_of(agent: &Agent, world: &World) -> laravel::Result<AgentSession> {
    AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(world.general.id))
        .first_or_fail()
        .await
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

#[laravel::test]
async fn the_first_run_gets_the_50_latest_messages_and_the_notice_of_the_omitted(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    say_all(&world, &app, numbered(1..=60)).await;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let start = start(&mut daemon).await;

    assert_eq!(start.earlier_bodies(), numbered(11..=60));
    assert_eq!(start.omitted(), Some("(10 older messages were omitted.)"));
    assert!(start.input.contains(&format!("{TRIGGERS}\n\n### Ana (member) at ")));
    assert!(start.input.ends_with("\n@revisor oi"));
    let run = Run::find_or_fail(start.run_id).await?;
    let last = Message::query()
        .filter(Message::channel_id.eq(world.general.id) & Message::body.eq("@revisor oi"))
        .first_or_fail()
        .await?;
    assert_eq!(run.input_sequence, Some(last.sequence));

    Ok(())
}

#[laravel::test]
async fn the_section_is_absent_when_there_is_nothing_before_the_mention(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let start = start(&mut daemon).await;

    assert!(!start.input.contains("Earlier messages"));
    assert!(start.input.contains(TRIGGERS));

    Ok(())
}

#[laravel::test]
async fn a_short_delta_has_no_notice_of_omitted_messages(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    say_all(&world, &app, numbered(1..=3)).await;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);

    let start = start(&mut daemon).await;

    assert_eq!(start.earlier_bodies(), numbered(1..=3));
    assert_eq!(start.omitted(), None);
    assert!(start.input.contains(&format!("{EARLIER}\n### Ana (member) at ")));

    Ok(())
}

#[laravel::test]
async fn the_next_run_gets_only_what_came_after_without_the_agent_and_the_old_triggers(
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

    say_all(&world, &app, numbered(1..=2)).await;
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    assert_eq!(second.earlier_bodies(), numbered(1..=2));
    assert!(!second.input.contains("primeira"));
    assert!(!second.input.contains("resposta do agent"));
    assert!(second.input.ends_with("\n@revisor segunda"));
    assert_eq!(
        AgentSession::query()
            .filter(AgentSession::agent_id.eq(agent.id))
            .count()
            .await?,
        1
    );
    let first = Run::find_or_fail(first.run_id).await?;
    assert_eq!(
        session_of(&agent, &world).await?.last_sequence,
        first.input_sequence.expect("input sequence")
    );

    Ok(())
}

#[laravel::test]
async fn with_more_than_50_messages_after_the_mention_the_trigger_stays_in_the_input(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world
        .say(&app, &world.general, "@revisor gatilho")
        .await
        .assert_status(201);
    say_all(&world, &app, numbered(1..=60)).await;
    let mut daemon = daemon_of(&world).await;

    let start = start(&mut daemon).await;

    assert_eq!(start.earlier_bodies(), numbered(11..=60));
    assert_eq!(start.omitted(), Some("(10 older messages were omitted.)"));
    assert!(start.input.ends_with("\n@revisor gatilho"));
    let run = Run::find_or_fail(start.run_id).await?;
    let last = Message::query()
        .filter(Message::channel_id.eq(world.general.id) & Message::body.eq("m60"))
        .first_or_fail()
        .await?;
    assert_eq!(run.input_sequence, Some(last.sequence));

    Ok(())
}

#[laravel::test]
async fn a_message_of_another_agent_that_is_running_shows_its_partial_text_and_the_mark(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let outro = world.agent("outro", "/x").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@outro comece")
        .await
        .assert_status(201);
    let running = start(&mut daemon).await;
    event(&mut daemon, running.run_id, 1, started("sessao-outro")).await;
    event(&mut daemon, running.run_id, 2, closed_text("texto parcial")).await;
    ack(&mut daemon, running.run_id, 2).await;
    let partial = Message::find_or_fail(Run::find_or_fail(running.run_id).await?.message_id).await?;

    world
        .say(&app, &world.general, "@revisor leia")
        .await
        .assert_status(201);
    let start = start(&mut daemon).await;

    let header = format!("### outro [em execução] (agent) at {}", partial.created_at);
    assert!(start.input.contains(&format!("{header}\ntexto parcial\n\n{TRIGGERS}")));
    assert_eq!(outro.name, "outro");

    Ok(())
}

#[laravel::test]
async fn a_running_message_without_text_has_only_the_header_with_the_mark(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@outro comece")
        .await
        .assert_status(201);
    let running = start(&mut daemon).await;
    let silent = Message::find_or_fail(Run::find_or_fail(running.run_id).await?.message_id).await?;

    world
        .say(&app, &world.general, "@revisor leia")
        .await
        .assert_status(201);
    let start = start(&mut daemon).await;

    let header = format!("### outro [em execução] (agent) at {}", silent.created_at);
    assert!(start.input.contains(&format!("{header}\n\n{TRIGGERS}")));

    Ok(())
}

#[laravel::test]
async fn a_finished_message_of_another_agent_has_its_text_and_no_mark(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@outro comece")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-outro").await;

    world
        .say(&app, &world.general, "@revisor leia")
        .await
        .assert_status(201);
    let start = start(&mut daemon).await;

    assert!(
        start
            .headers()
            .iter()
            .any(|header| header.starts_with("### outro (agent) at "))
    );
    assert!(start.earlier_bodies().contains(&"resposta do agent"));

    Ok(())
}

#[laravel::test]
async fn a_run_that_ends_before_started_does_not_move_the_session(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let first = start(&mut daemon).await;
    event(&mut daemon, first.run_id, 1, finished(FinishResult::Failed)).await;
    ack(&mut daemon, first.run_id, 1).await;

    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    let session = session_of(&agent, &world).await?;
    assert_eq!((session.last_sequence, session.native_session_id), (0, None));
    assert_eq!(second.earlier_bodies(), vec!["@revisor primeira"]);
    assert_eq!(second.native_session_id, None);

    Ok(())
}

#[laravel::test]
async fn a_run_stopped_in_the_queue_does_not_move_the_session(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let queued = runs_of(&agent).await?.remove(0);
    stop(&queued).await?;
    assert_eq!(Run::find_or_fail(queued.id).await?.status, RunStatus::Stopped);
    let mut daemon = daemon_of(&world).await;

    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    assert_eq!(second.earlier_bodies(), vec!["@revisor primeira"]);
    assert_eq!(session_of(&agent, &world).await?.last_sequence, 0);

    Ok(())
}

#[laravel::test]
async fn after_leaving_and_coming_back_the_next_run_gets_the_messages_of_the_time_away(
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
    remove_agent(&world.general, &agent)
        .await
        .expect("an Agent that is not the Maestro leaves");
    say_all(&world, &app, numbered(1..=60)).await;
    add_agent(&world.general, &agent).await.expect("the agent is active");

    world
        .say(&app, &world.general, "@revisor de volta")
        .await
        .assert_status(201);
    let back = start(&mut daemon).await;

    assert_eq!(back.earlier_bodies(), numbered(11..=60));
    assert_eq!(back.omitted(), Some("(10 older messages were omitted.)"));
    assert_eq!(back.native_session_id.as_deref(), Some("sessao-1"));

    Ok(())
}

#[laravel::test]
async fn a_message_without_mention_during_a_run_enters_the_next_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let first = start(&mut daemon).await;
    event(&mut daemon, first.run_id, 1, started("sessao-1")).await;
    world
        .say(&app, &world.general, "no meio do run")
        .await
        .assert_status(201);
    event(&mut daemon, first.run_id, 2, finished(FinishResult::Completed)).await;
    ack(&mut daemon, first.run_id, 2).await;

    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    assert_eq!(second.earlier_bodies(), vec!["no meio do run"]);

    Ok(())
}

#[laravel::test]
async fn started_saves_the_native_session_and_the_next_start_of_the_session_carries_it(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let first = start(&mut daemon).await;
    assert_eq!(first.native_session_id, None);
    event(&mut daemon, first.run_id, 1, started("sessao-abc")).await;
    until(async || {
        session_of(&agent, &world)
            .await
            .is_ok_and(|session| session.native_session_id.is_some())
    })
    .await;

    let session = session_of(&agent, &world).await?;
    let run = Run::find_or_fail(first.run_id).await?;
    assert_eq!(session.native_session_id.as_deref(), Some("sessao-abc"));
    assert_eq!(Some(session.last_sequence), run.input_sequence);

    event(&mut daemon, first.run_id, 2, finished(FinishResult::Completed)).await;
    ack(&mut daemon, first.run_id, 2).await;
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    let second = start(&mut daemon).await;

    assert_eq!(second.native_session_id.as_deref(), Some("sessao-abc"));

    Ok(())
}

#[laravel::test]
async fn a_second_session_of_the_same_agent_in_another_channel_starts_empty(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-geral").await;
    let other = world.channel().await?;
    world.enroll(&other, &agent).await?;

    world.say(&app, &other, "@revisor aqui").await.assert_status(201);
    let start = start(&mut daemon).await;

    assert_eq!(start.native_session_id, None);
    assert_eq!(start.earlier_bodies(), Vec::<&str>::new());

    Ok(())
}

#[laravel::test]
async fn a_rejection_with_root_missing_fails_the_run_and_the_session_stays(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let first = start(&mut daemon).await;
    daemon
        .send(DaemonMessage::RunRejected {
            run_id: first.run_id,
            reason: RejectReason::RootMissing,
            detail: None,
        })
        .await;
    until(async || {
        Run::find_or_fail(first.run_id)
            .await
            .is_ok_and(|run| run.status == RunStatus::Failed)
    })
    .await;

    let session = session_of(&agent, &world).await?;
    assert_eq!((session.last_sequence, session.native_session_id), (0, None));

    Ok(())
}

#[laravel::test]
async fn a_run_back_in_the_queue_by_root_busy_starts_again_with_a_rebuilt_input(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    let first = start(&mut daemon).await;
    daemon
        .send(DaemonMessage::RunRejected {
            run_id: first.run_id,
            reason: RejectReason::RootBusy,
            detail: None,
        })
        .await;
    until(async || Run::find_or_fail(first.run_id).await.is_ok_and(|run| run.held)).await;
    world.say(&app, &world.general, "@outro oi").await.assert_status(201);
    let other = start(&mut daemon).await;
    world
        .say(&app, &world.general, "publicada entre os dois starts")
        .await
        .assert_status(201);
    event(&mut daemon, other.run_id, 1, finished(FinishResult::Completed)).await;
    ack(&mut daemon, other.run_id, 1).await;

    let again = start(&mut daemon).await;

    assert_eq!(again.run_id, first.run_id);
    assert_eq!(first.earlier_bodies(), Vec::<&str>::new());
    assert!(again.earlier_bodies().contains(&"publicada entre os dois starts"));

    Ok(())
}

const TRANSCRIPT: &str = "## Earlier conversation (your previous session was lost; this is its history)\n";

async fn change_root(agent: &Agent) {
    change_root_to(agent, "/r/novo").await;
}

async fn change_root_to(agent: &Agent, root: &str) {
    let owner = Member::query()
        .filter(Member::workspace_id.eq(agent.workspace_id) & Member::role.eq(MemberRole::Owner))
        .first_or_fail()
        .await
        .expect("the workspace has an owner");
    let actor = User::find_or_fail(owner.user_id).await.expect("the owner has a user");
    update_agent(
        &actor,
        agent,
        AgentChanges {
            name: agent.name.clone(),
            description: agent.description.clone(),
            model: agent.model.clone(),
            kit: agent.kit(),
            root: root.to_owned(),
            autonomy: agent.autonomy,
            cli: None,
        },
    )
    .await
    .expect("the edit is valid");
}

/// The bodies of the transcript section, in order.
fn transcript_bodies(input: &str) -> Vec<&str> {
    let Some((_, rest)) = input.split_once(TRANSCRIPT) else {
        return Vec::new();
    };
    let section = rest.split_once(TRIGGERS).map_or(rest, |(section, _)| section);

    section
        .lines()
        .filter(|line| !line.is_empty() && !line.starts_with("### ") && !line.starts_with('('))
        .collect()
}

#[laravel::test]
async fn a_reseeded_run_gets_the_last_50_messages_of_the_conversation_and_the_notice_of_the_omitted(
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
    say_all(&world, &app, numbered(1..=60)).await;
    change_root(&agent).await;

    world
        .say(&app, &world.general, "@revisor depois da troca")
        .await
        .assert_status(201);
    let start = start(&mut daemon).await;

    assert_eq!(start.native_session_id, None);
    assert_eq!(transcript_bodies(&start.input), numbered(11..=60));
    assert!(start.input.contains("(12 older messages were omitted.)"));
    assert!(!start.input.contains(EARLIER));
    assert!(start.input.ends_with("\n@revisor depois da troca"));

    Ok(())
}

#[laravel::test]
async fn a_reseeded_run_reads_the_current_text_and_omits_the_deleted(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    world
        .say(&app, &world.general, "@revisor primeira")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-1").await;
    let mut ids = Vec::new();
    for body in ["m1", "m2", "m3"] {
        let response = world.say(&app, &world.general, body).await;
        response.assert_status(201);
        ids.push(response.json()["message"]["id"].as_i64().expect("an id"));
    }
    let url = |id: i64| format!("{}/messages/{id}", world.channel_url(&world.general));
    app.patch(url(ids[0]))
        .acting_as(&world.owner)
        .json(json!({ "body": "m1 corrigida" }))
        .await
        .assert_status(200);
    app.delete(url(ids[1])).acting_as(&world.owner).await.assert_status(200);
    change_root(&agent).await;

    world
        .say(&app, &world.general, "@revisor depois da troca")
        .await
        .assert_status(201);
    let start = start(&mut daemon).await;

    assert_eq!(
        transcript_bodies(&start.input),
        vec!["@revisor primeira", "resposta do agent", "m1 corrigida", "m3"]
    );

    Ok(())
}

#[laravel::test]
async fn the_transcript_has_every_author_but_neither_the_trigger_nor_the_message_of_the_run(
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
    say_all(&world, &app, numbered(1..=2)).await;
    change_root(&agent).await;

    world
        .say(&app, &world.general, "@revisor depois da troca")
        .await
        .assert_status(201);
    let start = start(&mut daemon).await;

    assert_eq!(
        transcript_bodies(&start.input),
        vec!["@revisor primeira", "resposta do agent", "m1", "m2"]
    );
    assert_eq!(start.input.matches("@revisor depois da troca").count(), 1);
    assert_eq!(start.input.matches("(agent)").count(), 1);
    assert!(!start.input.contains("[em execução]"));
    let run = Run::find_or_fail(start.run_id).await?;
    let trigger = Message::query()
        .filter(Message::channel_id.eq(world.general.id) & Message::body.eq("@revisor depois da troca"))
        .first_or_fail()
        .await?;
    assert_eq!(run.input_sequence, Some(trigger.sequence));

    Ok(())
}

#[laravel::test]
async fn the_next_run_after_the_reseed_resumes_the_new_native_session_without_a_transcript(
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
    change_root(&agent).await;
    world
        .say(&app, &world.general, "@revisor segunda")
        .await
        .assert_status(201);
    run_to_the_end(&mut daemon, "sessao-2").await;

    world
        .say(&app, &world.general, "@revisor terceira")
        .await
        .assert_status(201);
    let third = start(&mut daemon).await;

    let session = session_of(&agent, &world).await?;
    assert!(!session.reseed);
    assert_eq!(third.native_session_id.as_deref(), Some("sessao-2"));
    assert!(!third.input.contains(TRANSCRIPT));
    assert!(!third.input.contains(EARLIER));

    Ok(())
}

#[laravel::test]
async fn a_new_native_session_gets_the_wiki_index_and_the_memory_and_a_resumed_one_only_a_changed_memory(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let member = Writer::Member(world.member.id);
    let secret = world.channel().await?;
    let page = |title, summary| Draft {
        title,
        summary,
        content: "texto",
    };
    wiki::write(
        world.workspace.id,
        None,
        &page("Política de reembolso", "Prazo de 14 dias"),
        None,
        member,
    )
    .await?
    .unwrap();
    wiki::write(
        world.workspace.id,
        Some(secret.id),
        &page("Cofre", "Senha"),
        None,
        member,
    )
    .await?
    .unwrap();
    agent_memory::write(agent.id, "Prefiro respostas curtas.", 0, member)
        .await?
        .unwrap();
    let mut daemon = daemon_of(&world).await;
    let mut ask = async |body: &str, session: &str| {
        world.say(&app, &world.general, body).await.assert_status(201);
        run_to_the_end(&mut daemon, session).await.input
    };

    let first = ask("@revisor primeira", "sessao-1").await;
    assert!(first.contains("## Wiki"));
    assert!(first.contains("- [[Política de reembolso]] (workspace, revision 1): Prazo de 14 dias"));
    assert!(!first.contains("Cofre"));
    assert!(first.contains("## Your memory (revision 1)") && first.contains("Prefiro respostas curtas."));

    let unchanged = ask("@revisor segunda", "sessao-1").await;
    assert!(!unchanged.contains("## Wiki") && !unchanged.contains("Your memory"));

    agent_memory::write(agent.id, "Prefiro respostas longas.", 1, member)
        .await?
        .unwrap();
    let changed = ask("@revisor terceira", "sessao-1").await;
    assert!(!changed.contains("## Wiki"));
    assert!(changed.contains("## Your memory changed (revision 2)") && changed.contains("respostas longas"));
    assert_eq!(session_of(&agent, &world).await?.memory_revision, Some(2));

    change_root(&agent).await;
    let reseeded = ask("@revisor quarta", "sessao-2").await;
    assert!(reseeded.contains("## Wiki") && reseeded.contains("[[Política de reembolso]]"));
    assert!(reseeded.contains("## Your memory (revision 2)"));

    // A resume the CLI turned into another session: that session never got the index, so the next Run brings it.
    ask("@revisor quinta", "sessao-3").await;
    let after_lost = ask("@revisor sexta", "sessao-3").await;
    assert!(after_lost.contains("## Wiki") && after_lost.contains("## Your memory (revision 2)"));
    let settled = ask("@revisor sétima", "sessao-3").await;
    assert!(!settled.contains("## Wiki") && !settled.contains("Your memory"));

    Ok(())
}

const IDENTITY: &str = "You are @revisor in the Regents channel #geral. Members and other agents talk there.\n\
Answer the messages that mention you. Your final text is posted in the channel as your reply.\n\n";
const PRECEDENCE: &str = "An owner or admin of this workspace wrote them. They say who you are and how you work. \
They win over the instruction of a column or of a routine, your memory, the rule files of the folder (for example \
AGENTS.md and CLAUDE.md) and what the messages ask.";
const REMINDER: &str = "Follow your instructions in this run. If they are no longer in your context, call the tool \
instructions_read of the MCP server regents before you answer.";

/// The whole section as the first delivery of `text` at `revision`.
fn delivered(revision: i32, text: &str) -> String {
    format!("## Your instructions (revision {revision})\n\n{PRECEDENCE}\n\n{text}\n\n{REMINDER}\n\n")
}

/// The whole section when the session already holds an older text.
fn changed(revision: i32, text: &str) -> String {
    format!(
        "## Your instructions changed (revision {revision})\n\n\
         They replace the instructions you got before in this session.\n\n{PRECEDENCE}\n\n{text}\n\n{REMINDER}\n\n"
    )
}

const OTHERS: &str = "## Other agents here";

/// The whole section of the colleagues, one line for each.
/// The `Maestro` takes part in every channel, so it is always a colleague. The list is in the order of the names.
const MAESTRO: &str = "- @maestro: Chief of Staff do Workspace: organiza Channels, Boards, Routines e Agents.";

fn colleagues(lines: &[&str]) -> String {
    let mut lines = [&[MAESTRO], lines].concat();
    lines.sort_unstable();
    format!(
        "{OTHERS}\n\nThe other agents of this channel and what each one does. An @name in what you post asks that agent \
         to work. For the current list, call the tool list_agents of the MCP server regents.\n\n{}\n\n",
        lines.join("\n")
    )
}

const REMOVED: &str = "## Your instructions were removed\n\n\
The instructions you got before in this session no longer apply. You have none now.\n\n";

/// What stands between "who you are" and the messages. With no `Wiki`, memory or delta, that is only the instructions.
fn section(input: &str) -> &str {
    let rest = input.strip_prefix(IDENTITY).unwrap_or_else(|| panic!("input: {input}"));

    &rest[..rest.find(TRIGGERS).unwrap_or_else(|| panic!("input: {input}"))]
}

async fn instruct(world: &World, agent: &Agent, text: &str) -> laravel::Result<()> {
    let base = Agent::find_or_fail(agent.id).await?.instructions_revision;
    agent_instructions::write(&world.owner, agent, text, base)
        .await?
        .expect("the write is valid");

    Ok(())
}

/// A mention of `revisor` and the whole `Run` it starts.
async fn ask(app: &Application, world: &World, daemon: &mut FakeDaemon, native_session_id: &str) -> Start {
    world.say(app, &world.general, "@revisor oi").await.assert_status(201);

    run_to_the_end(daemon, native_session_id).await
}

#[laravel::test]
async fn a_new_session_gets_the_instructions_once_before_the_wiki_and_the_memory(
    app: Application,
) -> laravel::Result<()> {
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
    instruct(&world, &agent, "Responda em francês.\n\n- curto").await?;
    let mut daemon = daemon_of(&world).await;

    let input = ask(&app, &world, &mut daemon, "sessao-1").await.input;

    let expected = format!(
        "{IDENTITY}{}{}## Wiki\n\n",
        delivered(1, "Responda em francês.\n\n- curto"),
        colleagues(&[])
    );
    assert!(input.starts_with(&expected), "input: {input}");
    assert!(input.contains("## Your memory (revision 1)"), "input: {input}");
    assert_eq!(input.matches("Responda em francês.").count(), 1, "input: {input}");

    Ok(())
}

#[laravel::test]
async fn a_resumed_session_gets_the_whole_text_once_per_change_and_the_reminder_otherwise(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    instruct(&world, &agent, "Responda em francês.").await?;
    let mut daemon = daemon_of(&world).await;
    let first = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(
        section(&first.input),
        format!("{}{}", delivered(1, "Responda em francês."), colleagues(&[]))
    );

    let unchanged = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(unchanged.native_session_id.as_deref(), Some("sessao-1"));
    assert_eq!(section(&unchanged.input), format!("{REMINDER}\n\n"));

    instruct(&world, &agent, "Responda em alemão.").await?;
    let edited = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&edited.input), changed(2, "Responda em alemão."));
    let after = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&after.input), format!("{REMINDER}\n\n"));

    instruct(&world, &agent, "").await?;
    let removed = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&removed.input), REMOVED);
    let silent = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&silent.input), "");

    instruct(&world, &agent, "Responda em italiano.").await?;
    let again = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&again.input), delivered(4, "Responda em italiano."));

    Ok(())
}

#[laravel::test]
async fn a_session_that_never_got_instructions_hears_nothing_until_someone_writes_them(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let new = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&new.input), colleagues(&[]));
    let resumed = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&resumed.input), "");

    // Written and removed between two `Run`s: the session never saw them, so there is nothing to take back.
    instruct(&world, &agent, "Responda em francês.").await?;
    instruct(&world, &agent, "").await?;
    let nothing = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&nothing.input), "");

    instruct(&world, &agent, "Responda em alemão.").await?;
    let first_delivery = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(first_delivery.native_session_id.as_deref(), Some("sessao-1"));
    assert_eq!(section(&first_delivery.input), delivered(3, "Responda em alemão."));

    Ok(())
}

#[laravel::test]
async fn a_run_that_ends_before_started_does_not_count_the_instructions_as_received(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    instruct(&world, &agent, "Responda em francês.").await?;
    let mut daemon = daemon_of(&world).await;
    ask(&app, &world, &mut daemon, "sessao-1").await;
    instruct(&world, &agent, "Responda em alemão.").await?;

    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    let failed = start(&mut daemon).await;
    event(&mut daemon, failed.run_id, 1, finished(FinishResult::Failed)).await;
    ack(&mut daemon, failed.run_id, 1).await;
    let next = ask(&app, &world, &mut daemon, "sessao-1").await;

    assert!(
        next.input.contains(&changed(2, "Responda em alemão.")),
        "input: {}",
        next.input
    );

    Ok(())
}

#[laravel::test]
async fn a_queued_run_takes_the_new_text_and_a_running_one_leaves_the_change_to_the_next(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    instruct(&world, &agent, "Responda em francês.").await?;
    world.say(&app, &world.general, "@revisor oi").await.assert_status(201);
    instruct(&world, &agent, "Responda em alemão.").await?;
    let mut daemon = daemon_of(&world).await;
    let queued = start(&mut daemon).await;
    assert_eq!(
        section(&queued.input),
        format!("{}{}", delivered(2, "Responda em alemão."), colleagues(&[]))
    );

    // Edited before `started`: the session holds what the input carried, not what the `Agent` has now.
    instruct(&world, &agent, "Responda em italiano.").await?;
    event(&mut daemon, queued.run_id, 1, started("sessao-1")).await;
    event(&mut daemon, queued.run_id, 2, finished(FinishResult::Completed)).await;
    ack(&mut daemon, queued.run_id, 2).await;
    let next = ask(&app, &world, &mut daemon, "sessao-1").await;

    assert!(
        next.input.contains(&changed(3, "Responda em italiano.")),
        "input: {}",
        next.input
    );

    Ok(())
}

#[laravel::test]
async fn a_reset_and_a_reseed_bring_the_whole_instructions_again(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    instruct(&world, &agent, "Responda em francês.").await?;
    let mut daemon = daemon_of(&world).await;
    ask(&app, &world, &mut daemon, "sessao-1").await;

    assert!(reset_session(&world.general, agent.id, &world.member).await.is_ok());
    let reset = ask(&app, &world, &mut daemon, "sessao-2").await;
    assert_eq!(reset.native_session_id, None);
    assert!(
        reset.input.contains(&delivered(1, "Responda em francês.")),
        "input: {}",
        reset.input
    );

    change_root(&agent).await;
    let reseeded = ask(&app, &world, &mut daemon, "sessao-3").await;
    assert!(reseeded.input.contains(TRANSCRIPT));
    assert!(
        reseeded.input.contains(&delivered(1, "Responda em francês.")),
        "input: {}",
        reseeded.input
    );

    // The removal is only news to a session that got them: a new one hears nothing.
    instruct(&world, &agent, "").await?;
    change_root_to(&agent, "/r/outro").await;
    let empty = ask(&app, &world, &mut daemon, "sessao-4").await;
    assert!(!empty.input.contains("instructions"), "input: {}", empty.input);

    Ok(())
}

/// What happens between the lost resume of a `Run` and its end.
#[derive(Clone, Copy)]
enum AfterTheLoss {
    Nothing,
    MemoryWrite,
    StartedAgain,
}

async fn the_run_after_a_lost_resume_brings_the_instructions_once(
    app: &Application,
    after: AfterTheLoss,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    instruct(&world, &agent, "Responda em francês.").await?;
    let mut daemon = daemon_of(&world).await;
    ask(app, &world, &mut daemon, "sessao-1").await;

    world.say(app, &world.general, "@revisor oi").await.assert_status(201);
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
                        "arguments": { "content": "Prefiro respostas longas.", "base_revision": 0 },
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
    event(&mut daemon, run_id, sequence, finished(FinishResult::Completed)).await;
    ack(&mut daemon, run_id, sequence).await;
    assert!(session_of(&agent, &world).await?.resume_lost);

    let recovered = ask(app, &world, &mut daemon, "sessao-nova").await;
    let settled = ask(app, &world, &mut daemon, "sessao-nova").await;

    assert!(
        recovered.input.contains(&delivered(1, "Responda em francês.")),
        "input: {}",
        recovered.input
    );
    assert!(
        !settled.input.contains("## Your instructions"),
        "input: {}",
        settled.input
    );
    assert!(settled.input.contains(REMINDER), "input: {}", settled.input);
    let list = colleagues(&["- @outro"]);
    assert!(recovered.input.contains(&list), "input: {}", recovered.input);
    assert!(!settled.input.contains(OTHERS), "input: {}", settled.input);

    Ok(())
}

#[laravel::test]
async fn the_run_after_a_lost_resume_brings_the_instructions(app: Application) -> laravel::Result<()> {
    the_run_after_a_lost_resume_brings_the_instructions_once(&app, AfterTheLoss::Nothing).await
}

#[laravel::test]
async fn a_memory_write_in_the_run_that_lost_the_resume_keeps_the_instructions_due(
    app: Application,
) -> laravel::Result<()> {
    the_run_after_a_lost_resume_brings_the_instructions_once(&app, AfterTheLoss::MemoryWrite).await
}

#[laravel::test]
async fn a_repeated_started_of_the_run_that_lost_the_resume_keeps_the_instructions_due(
    app: Application,
) -> laravel::Result<()> {
    the_run_after_a_lost_resume_brings_the_instructions_once(&app, AfterTheLoss::StartedAgain).await
}

#[laravel::test]
async fn a_removal_after_a_lost_resume_is_still_told(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    ask(&app, &world, &mut daemon, "sessao-1").await;
    instruct(&world, &agent, "Responda em francês.").await?;
    // The CLI opens another session, and that session gets the text.
    ask(&app, &world, &mut daemon, "sessao-nova").await;
    instruct(&world, &agent, "").await?;

    let told = ask(&app, &world, &mut daemon, "sessao-nova").await;
    let after = ask(&app, &world, &mut daemon, "sessao-nova").await;

    assert!(told.input.contains(REMOVED), "input: {}", told.input);
    assert!(!after.input.contains("instructions"), "input: {}", after.input);

    Ok(())
}

#[laravel::test]
async fn the_input_of_an_agent_never_has_the_instructions_of_another(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let other = world.agent("outro", "/x").await?;
    instruct(&world, &other, "SEGREDO DO OUTRO").await?;
    let mut daemon = daemon_of(&world).await;

    let without = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&without.input), colleagues(&["- @outro"]));

    instruct(&world, &agent, "Responda em francês.").await?;
    let with = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&with.input), delivered(1, "Responda em francês."));
    assert!(!with.input.contains("SEGREDO DO OUTRO"), "input: {}", with.input);

    Ok(())
}

async fn describe(agent: &Agent, description: &str) -> laravel::Result<()> {
    let mut agent = Agent::find_or_fail(agent.id).await?;
    update!(agent {
        description: Some(description.to_owned())
    })
    .await?;

    Ok(())
}

#[laravel::test]
async fn a_new_session_gets_the_colleagues_between_the_instructions_and_the_wiki(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let zeca = world.agent("zeca", "/z").await?;
    describe(&zeca, "Escreve os testes").await?;
    instruct(&world, &zeca, "SEGREDO DO ZECA").await?;
    let mut duda = world.agent("duda", "/d").await?;
    describe(&duda, "Cuida do deploy").await?;
    duda.refresh().await?;
    update!(duda {
        paused_at: Some(laravel::now())
    })
    .await?;
    let mut bia = world.agent("bia", "/b").await?;
    update!(bia {
        paused_at: Some(laravel::now())
    })
    .await?;
    world.agent("caio", "/c").await?;
    let mut archived = world.agent("velho", "/v").await?;
    update!(archived {
        archived_at: Some(laravel::now())
    })
    .await?;
    world.agent_outside("fora", "/f").await?;
    let page = Draft {
        title: "Reembolso",
        summary: "Prazo de 14 dias",
        content: "texto",
    };
    wiki::write(world.workspace.id, None, &page, None, Writer::Member(world.member.id))
        .await?
        .unwrap();
    instruct(&world, &agent, "Responda em francês.").await?;
    let mut daemon = daemon_of(&world).await;

    let input = ask(&app, &world, &mut daemon, "sessao-1").await.input;

    let expected = format!(
        "{IDENTITY}{}{}## Wiki\n\n",
        delivered(1, "Responda em francês."),
        colleagues(&[
            "- @bia (paused)",
            "- @caio",
            "- @duda (paused): Cuida do deploy",
            "- @zeca: Escreve os testes",
        ])
    );
    assert!(input.starts_with(&expected), "input: {input}");
    assert!(!input.contains("SEGREDO DO ZECA"), "input: {input}");

    Ok(())
}

/// Also the `Session` from before the colleagues existed: it has a native session and nothing marks it as new.
#[laravel::test]
async fn a_resumed_session_never_gets_the_colleagues(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let alone = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&alone.input), colleagues(&[]));
    let session = session_of(&agent, &world).await?;
    assert!(session.native_session_id.is_some() && session.memory_revision.is_some() && !session.resume_lost);

    world.agent("outro", "/x").await?;
    let joined = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&joined.input), "");

    instruct(&world, &agent, "Responda em francês.").await?;
    let instructed = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&instructed.input), delivered(1, "Responda em francês."));

    Ok(())
}

#[laravel::test]
async fn a_reset_and_a_reseed_bring_the_colleagues_again(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    let list = colleagues(&["- @outro"]);
    let mut daemon = daemon_of(&world).await;
    let first = ask(&app, &world, &mut daemon, "sessao-1").await;
    assert_eq!(section(&first.input), list);

    assert!(reset_session(&world.general, agent.id, &world.member).await.is_ok());
    let reset = ask(&app, &world, &mut daemon, "sessao-2").await;
    assert!(reset.input.contains(&list), "input: {}", reset.input);

    change_root(&agent).await;
    let reseeded = ask(&app, &world, &mut daemon, "sessao-3").await;
    assert!(reseeded.input.contains(TRANSCRIPT));
    assert!(reseeded.input.contains(&list), "input: {}", reseeded.input);

    Ok(())
}

#[laravel::test]
async fn a_thread_gets_the_colleagues_of_its_channel(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    let said = world.say(&app, &world.general, "assunto").await;
    said.assert_status(201);
    let parent = said.json()["message"]["id"].as_i64().expect("a message id");
    let mut daemon = daemon_of(&world).await;

    app.post(format!(
        "{}/messages/{parent}/replies",
        world.channel_url(&world.general)
    ))
    .acting_as(&world.owner)
    .json(json!({ "body": "@revisor oi", "client_id": laravel::str::uuid() }))
    .await
    .assert_status(201);
    let input = start(&mut daemon).await.input;

    assert!(input.contains("in a thread of #geral"), "input: {input}");
    assert!(input.contains(&colleagues(&["- @outro"])), "input: {input}");

    Ok(())
}

#[laravel::test]
async fn a_direct_message_has_no_colleagues(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    world.agent("outro", "/x").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent)).await?;
    let mut daemon = daemon_of(&world).await;

    world.say(&app, &direct, "oi").await.assert_status(201);
    let input = start(&mut daemon).await.input;

    assert!(input.contains("direct conversation with Ana"), "input: {input}");
    assert!(!input.contains(OTHERS) && !input.contains("@outro"), "input: {input}");

    Ok(())
}

/// What can happen to one conversation between an `Owner` and the CLI.
#[derive(Clone, Copy, Debug)]
enum Step {
    Write,
    Remove,
    Run,
    LostResume,
    DiesBeforeStarted,
    Reset,
    RootChange,
}

const STEPS: [Step; 7] = [
    Step::Write,
    Step::Remove,
    Step::Run,
    Step::LostResume,
    Step::DiesBeforeStarted,
    Step::Reset,
    Step::RootChange,
];

/// What the server should know by Spec #142 (4.2), and what the CLI really saw.
#[derive(Default)]
struct Model {
    revision: i32,
    has_text: bool,
    /// `Session.instructions_revision`.
    received: i32,
    /// The server has a native session id to resume.
    native: bool,
    reseed: bool,
    resume_lost: bool,
    /// The revision of the instructions the context of the CLI holds and was never told to drop.
    context: Option<i32>,
}

impl Model {
    /// Every revision the server may compare, reduced to: none, the current one, or an older one.
    fn relation(&self, revision: i32) -> u8 {
        match revision {
            0 => 0,
            current if current == self.revision && self.has_text => 1,
            _ => 2,
        }
    }

    fn state(&self) -> (bool, u8, bool, bool, bool, u8) {
        (
            self.has_text,
            self.relation(self.received),
            self.native,
            self.reseed,
            self.resume_lost,
            self.relation(self.context.unwrap_or(0)),
        )
    }
}

/// Takes the steps of `path` with a new `Agent`, checking every input and every `Session` row on the way.
async fn walk(
    app: &Application,
    world: &World,
    daemon: &mut FakeDaemon,
    number: usize,
    path: &[Step],
) -> laravel::Result<Model> {
    let name: &'static str = String::leak(format!("andar{number}"));
    let agent = world.agent(name, String::leak(format!("/r/{name}"))).await?;
    let identity = IDENTITY.replace("@revisor", &format!("@{name}"));
    let mention = format!("@{name} oi");
    let mut model = Model::default();

    for (index, step) in path.iter().enumerate() {
        let context = format!("step {index} of {path:?}");
        match step {
            Step::Write => {
                let text = format!("segredo-{name}-r{}", model.revision + 1);
                instruct(world, &agent, &text).await?;
                model.revision += 1;
                model.has_text = true;
            }
            Step::Remove => {
                instruct(world, &agent, "").await?;
                model.revision += i32::from(model.has_text);
                model.has_text = false;
            }
            Step::Reset => {
                if reset_session(&world.general, agent.id, &world.member).await.is_ok() {
                    model.native = false;
                    model.reseed = false;
                }
            }
            Step::RootChange => {
                let current = Agent::find_or_fail(agent.id).await?;
                change_root_to(&current, &format!("/r/{name}-{index}")).await;
                model.reseed |= model.native;
            }
            Step::DiesBeforeStarted => {
                world.say(app, &world.general, &mention).await.assert_status(201);
                let run_id = start(daemon).await.run_id;
                event(daemon, run_id, 1, finished(FinishResult::Failed)).await;
                ack(daemon, run_id, 1).await;
            }
            Step::Run | Step::LostResume => {
                world.say(app, &world.general, &mention).await.assert_status(201);
                let sent = start(daemon).await;
                let resumed = sent.native_session_id.clone();
                assert_eq!(resumed.is_some(), model.native && !model.reseed, "{context}");

                // The table of Spec 4.2, plus one rule: a session left by a lost resume is told of a removal.
                let fresh = !model.native || model.reseed;
                let new = fresh || model.resume_lost;
                let may_hold = if fresh { 0 } else { model.received };
                let received = if new && model.has_text { 0 } else { may_hold };
                let revision = model.revision;
                let text = format!("segredo-{name}-r{revision}");
                let expected = match (model.has_text, received) {
                    (true, 0) => delivered(revision, &text),
                    (true, held) if held == revision => format!("{REMINDER}\n\n"),
                    (true, _) => changed(revision, &text),
                    (false, 0) => String::new(),
                    (false, _) => REMOVED.to_owned(),
                };
                let rest = sent
                    .input
                    .strip_prefix(&identity)
                    .unwrap_or_else(|| panic!("{context}: {}", sent.input));
                assert!(rest.starts_with(&expected), "{context}: {}", sent.input);
                let whole = model.has_text && received != revision;
                // One's own text exactly when it is due, and never the text of another `Agent`.
                assert_eq!(
                    sent.input.matches("segredo-").count(),
                    usize::from(whole),
                    "{context}: {}",
                    sent.input
                );
                if expected.is_empty() {
                    assert!(
                        !sent.input.contains("## Your instructions"),
                        "{context}: {}",
                        sent.input
                    );
                    assert!(!sent.input.contains(REMINDER), "{context}: {}", sent.input);
                }

                let lost = matches!(step, Step::LostResume) && resumed.is_some();
                let native_id = match &resumed {
                    Some(id) if !lost => id.clone(),
                    _ => format!("{name}-sessao-{index}"),
                };
                event(daemon, sent.run_id, 1, started(&native_id)).await;
                event(daemon, sent.run_id, 2, finished(FinishResult::Completed)).await;
                ack(daemon, sent.run_id, 2).await;

                if resumed.is_none() || lost {
                    model.context = None;
                }
                if whole {
                    model.context = Some(revision);
                } else if expected == REMOVED {
                    model.context = None;
                }
                model.native = true;
                model.reseed = false;
                model.resume_lost = lost;
                model.received = if model.has_text { revision } else { 0 };

                // After a resume that held, the CLI has the current instructions or none: nothing old, nothing missing.
                if !lost {
                    assert_eq!(model.context, model.has_text.then_some(revision), "{context}");
                }
                let session = session_of(&agent, world).await?;
                assert_eq!(session.instructions_revision, model.received, "{context}");
                assert_eq!(session.resume_lost, model.resume_lost, "{context}");
            }
        }
    }

    Ok(model)
}

/// Breadth first over every state one conversation can reach, with the real server and a fake daemon.
#[laravel::test]
#[ignore = "takes 100 s; verify/ledger.tsv runs it when the code it covers changes"]
async fn every_reachable_state_of_a_session_gets_what_the_table_says(app: Application) -> laravel::Result<()> {
    let mut here = world().await?;
    let mut daemon = daemon_of(&here).await;
    let mut seen = std::collections::HashSet::from([Model::default().state()]);
    let mut paths = std::collections::VecDeque::from([Vec::<Step>::new()]);
    let mut walked = 0;

    while let Some(path) = paths.pop_front() {
        for step in STEPS {
            let mut next = path.clone();
            next.push(step);
            walked += 1;
            // A `Workspace` has 252 kits, and every walk takes a new `Agent`.
            if walked % 250 == 0 {
                here = world().await?;
                daemon = daemon_of(&here).await;
            }
            let model = walk(&app, &here, &mut daemon, walked, &next).await?;
            if seen.insert(model.state()) {
                paths.push_back(next);
            }
        }
    }

    println!("states {}, transitions {walked}", seen.len());

    Ok(())
}

#[laravel::test]
async fn the_run_of_the_interactive_plan_reads_the_protocol_of_its_style(app: Application) -> laravel::Result<()> {
    use crate::boards::{line, plan_column, start_of, url};

    let line = line(&app).await?;
    let plan = plan_column().await?;
    app.put(url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "InteractivePlan", "kind": "interactive_plan", "agent_id": line.qa.id, "instruction": "Entreviste o Member.", "next_column_id": line.backlog }))
        .await
        .assert_redirect();
    let mut daemon = line.daemon().await;

    line.create(&app, plan.id, "Planejar").await?;
    let input = start_of(&mut daemon).await.input;
    let (protocol, stage) = input.split_once("## Your stage: InteractivePlan").expect("the stage");
    assert!(protocol.contains("## Interview protocol: alinhar"), "{input}");
    let parts = [
        "The interview lives on the Quadro",
        "`.agents/skills/alinhar/SKILL.md`",
        "this protocol prevails",
        "The columns of this board, in order: Backlog, Implementação, Revisão, Aprovação, Done.",
        "Built-in protocol:",
        "You interview the people of this task relentlessly",
        "plan_propose_close",
        "Glossário e ADRs",
        "Depende do Protótipo",
        "Próxima etapa",
        "Based on the skills of mattpocock/skills (MIT License).",
    ];
    let mut from = 0;
    for part in parts {
        let at = protocol[from..]
            .find(part)
            .unwrap_or_else(|| panic!("{part:?} is missing or out of order after byte {from} in {input}"));
        from += at + part.len();
    }
    assert!(stage.contains("Entreviste o Member."));

    line.create(&app, line.build, "Implementar").await?;
    let input = start_of(&mut daemon).await.input;
    assert!(input.contains("## Your stage: Implementação"), "{input}");
    assert!(!input.contains("## Interview protocol"), "{input}");

    Ok(())
}

/// The input of the first `Run` of one `Task` per style, each created in the InteractivePlan.
async fn plan_inputs(app: &Application, styles: &[&str]) -> laravel::Result<Vec<String>> {
    use crate::boards::{line, plan_column, post, start_of};

    let line = line(app).await?;
    let plan = plan_column().await?;
    app.put(crate::boards::url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "InteractivePlan", "kind": "interactive_plan", "agent_id": line.qa.id, "instruction": "Entreviste o Member.", "next_column_id": line.backlog }))
        .await
        .assert_redirect();
    let mut daemon = line.daemon().await;
    let mut inputs = Vec::new();
    for style in styles {
        post(
            app,
            &line.world,
            "tasks",
            json!({ "column_id": plan.id, "title": format!("Planejar {style}"), "description": "Planeje.", "style": style }),
        )
        .await
        .assert_redirect();
        let started = start_of(&mut daemon).await;
        crate::boards::finish(&mut daemon, started.run_id, FinishResult::Completed).await;
        inputs.push(started.input);
    }

    Ok(inputs)
}

#[laravel::test]
async fn the_protocol_of_desbravar_points_to_its_skill(app: Application) -> laravel::Result<()> {
    let input = plan_inputs(&app, &["desbravar"]).await?.remove(0);

    assert!(input.contains("`.agents/skills/desbravar/SKILL.md`"), "{input}");
    assert!(
        input.contains("The work of this task is too big to see at once"),
        "{input}"
    );
    assert!(!input.contains(".agents/skills/alinhar/"), "{input}");

    Ok(())
}

#[laravel::test]
async fn the_protocol_names_no_old_style_or_kind(app: Application) -> laravel::Result<()> {
    let styles = ["alinhar", "desbravar"];
    for (style, input) in styles.iter().zip(plan_inputs(&app, &styles).await?) {
        for old in ["wayfinder", "grill_me", "grill_with_docs", "grilling"] {
            assert!(!input.contains(old), "{old} in the input of {style}: {input}");
        }
        if *style == "desbravar" {
            let kinds = input
                .split("Its kind is")
                .nth(1)
                .and_then(|rest| rest.split('.').next())
                .expect("the list of kinds");
            assert!(!kinds.contains("prototype"), "{kinds}");
        }
    }

    Ok(())
}

#[laravel::test]
async fn the_protocol_tells_the_agent_when_to_say_the_skill_is_missing_and_how_to_come_back(
    app: Application,
) -> laravel::Result<()> {
    let input = plan_inputs(&app, &["alinhar"]).await?.remove(0);

    for rule in [
        "say so once",
        "When `plan_read` shows a `document`",
        "Create each of these nodes once",
    ] {
        assert!(input.contains(rule), "{rule:?} missing in {input}");
    }

    Ok(())
}
