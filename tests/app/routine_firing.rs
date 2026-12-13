use crate::support;

use app::actions::agent_instructions;
use app::actions::device_channel::Presence;
use app::actions::routines::{fire_due, fire_now};
use app::models::{
    Agent, AgentSession, BudgetWindow, Channel, DeviceGrant, FiringOutcome, FiringStatus, Message, Routine,
    RoutineFiring, Run, RunCause, RunStatus, WaitReason,
};
use laravel::model::update;
use laravel::task;
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use support::fake_daemon::FakeDaemon;
use support::world::{World, run_count, runs_of, world};

const EIGHT_AM: &str = "2026-12-01T11:00:00Z";
const EXHAUSTED: &str = "@nora não rodou: Budget diário esgotado (1.200 / 1.000) · volta às 00:00";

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

async fn send(daemon: &FakeDaemon, run_id: i64, sequence: i64, event: RunEvent) {
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence,
            event,
        })
        .await;
}

fn tokens(input: u64) -> Tokens {
    Tokens {
        input,
        cache_write: 0,
        cache_read: 0,
        output: 1,
    }
}

fn finished(result: FinishResult) -> RunEvent {
    RunEvent::Finished {
        result,
        exit_code: Some(0),
        error: None,
        tokens: tokens(1),
        stderr: None,
    }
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

/// The daemon starts the `Run` it just received, and finishes it with `result`.
async fn run_until(daemon: &mut FakeDaemon, native_session_id: &str, result: FinishResult) -> Start {
    let start = start(daemon).await;
    let started = RunEvent::Started {
        native_session_id: native_session_id.to_owned(),
    };
    send(daemon, start.run_id, 1, started).await;
    let text = Part::Text {
        text: "resposta".to_owned(),
    };
    send(daemon, start.run_id, 2, RunEvent::PartClosed { index: 0, part: text }).await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: start.run_id,
            sequence: 2
        })
    );
    send(daemon, start.run_id, 3, finished(result)).await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: start.run_id,
            sequence: 3
        })
    );

    start
}

fn at(instant: &str) -> Timestamp {
    instant.parse().expect("a valid instant")
}

/// The `Routine` is due at `instant`, and the clock of the app stops 15 seconds after it, as a tick would see it.
async fn due_at(app: &Application, routine: &Routine, instant: &str) -> laravel::Result<()> {
    let mut routine = Routine::find_or_fail(routine.id).await?;
    update!(routine { next_at: at(instant) }).await?;
    app.travel_to(at(instant) + 15.seconds());

    Ok(())
}

async fn firings_of(routine: &Routine) -> laravel::Result<Vec<RoutineFiring>> {
    RoutineFiring::query()
        .filter(RoutineFiring::routine_id.eq(routine.id))
        .order_by(RoutineFiring::id)
        .get()
        .await
}

async fn status_of(firing: &RoutineFiring) -> laravel::Result<FiringStatus> {
    let firing = RoutineFiring::find_or_fail(firing.id).await?;
    let run = match firing.run_id {
        Some(id) => Some(Run::find_or_fail(id).await?),
        None => None,
    };

    Ok(FiringStatus::of(&firing, run.as_ref()))
}

/// The `Message`s of `channel` that no one wrote, oldest first.
async fn notices(channel_id: i64) -> laravel::Result<Vec<Message>> {
    Message::query()
        .filter(
            Message::channel_id.eq(channel_id)
                & Message::member_id.is_null()
                & Message::agent_id.is_null()
                & Message::routine_id.is_null(),
        )
        .order_by(Message::sequence)
        .get()
        .await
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

/// A finished `Run` of the `Agent` that spent `input` tokens a second ago, which counts in today's window.
async fn spent(agent: &Agent, input: i64) -> laravel::Result<Run> {
    Run::factory()
        .for_(Run::agent, agent)
        .state(move |run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(input)
                .triggered_at(laravel::now().minus(1.seconds()))
        })
        .create()
        .await
}

async fn threads_of(world: &World) -> laravel::Result<u64> {
    Channel::query()
        .filter(Channel::root_channel_id.eq(world.general.id))
        .count()
        .await
}

#[laravel::test]
async fn the_start_of_a_firing_has_a_fresh_session_the_header_and_the_instruction_once(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma o dia anterior.").await?;
    due_at(&app, &routine, EIGHT_AM).await?;
    let mut daemon = daemon_of(&world).await;

    fire_due().await?;

    let start = start(&mut daemon).await;
    assert_eq!(start.native_session_id, None);
    let input = &start.input;
    for line in [
        "You are @nora, running the routine \"Resumo da manhã\" in #geral.",
        "Routine: Resumo da manhã",
        "Scheduled for: 2026-12-01 08:00 (America/Sao_Paulo)",
        "Manual run: no",
        "Last completed run: none yet",
        "## Instruction",
    ] {
        assert!(input.contains(line), "missing {line:?} in:\n{input}");
    }
    assert_eq!(input.matches("Resuma o dia anterior.").count(), 1, "{input}");
    assert!(!input.contains("The message this thread replies to"), "{input}");
    assert!(input.contains("### Resumo da manhã (routine) at "), "{input}");

    Ok(())
}

#[laravel::test]
async fn the_next_firing_starts_a_new_session_and_its_header_links_the_last_completed_thread(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    due_at(&app, &routine, "2026-11-30T11:00:00Z").await?;
    let mut daemon = daemon_of(&world).await;
    fire_due().await?;
    let first = run_until(&mut daemon, "native-1", FinishResult::Completed).await;
    let first_run = Run::find_or_fail(first.run_id).await?;
    let first_thread = Channel::find_or_fail(first_run.channel_id).await?;
    let session = AgentSession::query()
        .filter(AgentSession::channel_id.eq(first_thread.id))
        .first_or_fail()
        .await?;
    assert_eq!(session.native_session_id.as_deref(), Some("native-1"));

    due_at(&app, &routine, EIGHT_AM).await?;
    fire_due().await?;

    let second = start(&mut daemon).await;
    assert_eq!(
        second.native_session_id, None,
        "nothing of the conversation before comes along"
    );
    let second_run = Run::find_or_fail(second.run_id).await?;
    assert_ne!(second_run.channel_id, first_thread.id);
    let link = format!(
        "/workspaces/{}/channels/{}?thread={}",
        world.workspace.id,
        world.general.id,
        first_thread.parent_message_id.expect("a root message")
    );
    let expected = format!("Last completed run: 2026-11-30 08:00 (America/Sao_Paulo) · {link}");
    assert!(
        second.input.contains(&expected),
        "missing {expected:?} in:\n{}",
        second.input
    );
    assert!(
        second
            .input
            .contains("Scheduled for: 2026-12-01 08:00 (America/Sao_Paulo)")
    );
    assert_eq!(threads_of(&world).await?, 2);

    Ok(())
}

#[laravel::test]
async fn run_now_says_it_is_manual_in_the_header(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let mut routine = world.routine(&agent, "Resuma.").await?;
    update!(routine {
        next_at: laravel::now().timestamp() + 5.hours(),
    })
    .await?;
    let mut daemon = daemon_of(&world).await;

    fire_now(&routine).await?;

    let start = start(&mut daemon).await;
    assert!(start.input.contains("Manual run: yes"), "{}", start.input);

    Ok(())
}

#[laravel::test]
async fn a_mention_in_the_instruction_triggers_no_other_agent(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let nora = world.agent("nora", "/r").await?;
    let bia = world.agent("bia", "/b").await?;
    let routine = world.routine(&nora, "@bia revise o que o time fez ontem.").await?;

    fire_due().await?;

    assert_eq!(runs_of(&nora).await?.len(), 1);
    assert!(
        runs_of(&bia).await?.is_empty(),
        "a mention in the instruction runs no one"
    );
    assert_eq!(firings_of(&routine).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn a_firing_with_the_budget_exhausted_is_dropped_with_a_notice_and_no_run(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    set_agent_budget(&agent, 1_000).await?;
    spent(&agent, 1_200).await?;
    let routine = world.routine(&agent, "Resuma.").await?;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings.len(), 1);
    assert_eq!(
        (firings[0].outcome, firings[0].run_id),
        (Some(FiringOutcome::Dropped), None)
    );
    assert_eq!(status_of(&firings[0]).await?, FiringStatus::Dropped);
    assert_eq!(runs_of(&agent).await?.len(), 1, "only the finished Run of the window");
    assert_eq!(threads_of(&world).await?, 0);
    let bodies: Vec<String> = notices(world.general.id)
        .await?
        .into_iter()
        .map(|notice| notice.body)
        .collect();
    assert_eq!(bodies, [format!("{EXHAUSTED} (Routine Resumo da manhã)")]);
    assert_eq!(
        firings[0].reason.as_deref(),
        EXHAUSTED.split_once(": ").map(|(_, why)| why),
        "the history says which ceiling and when it comes back, like the notice"
    );
    let message_by_routine = Message::query()
        .filter(Message::routine_id.eq(routine.id))
        .count()
        .await?;
    assert_eq!(message_by_routine, 0, "a dropped Firing leaves no root message");

    let mut again = Routine::find_or_fail(routine.id).await?;
    update!(again {
        next_at: laravel::now().timestamp() - 1.minutes()
    })
    .await?;
    fire_due().await?;
    let firings = firings_of(&routine).await?;
    assert_eq!(firings[1].outcome, Some(FiringOutcome::Dropped));
    assert_eq!(
        notices(world.general.id).await?.len(),
        1,
        "one notice per window: the next drops are only in the history"
    );

    Ok(())
}

#[laravel::test]
async fn a_firing_with_the_device_grant_revoked_is_dropped_with_a_notice_and_no_run(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant {
        revoked_at: laravel::now().timestamp(),
    })
    .await?;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings[0].outcome, Some(FiringOutcome::Dropped));
    assert_eq!(status_of(&firings[0]).await?, FiringStatus::Dropped);
    assert_eq!(run_count(RunStatus::Queued).await?, 0);
    assert_eq!(runs_of(&agent).await?.len(), 0);
    let bodies: Vec<String> = notices(world.general.id)
        .await?
        .into_iter()
        .map(|notice| notice.body)
        .collect();
    assert_eq!(
        bodies,
        ["@nora não rodou: o acesso do Device foi revogado (Routine Resumo da manhã)"]
    );

    Ok(())
}

#[laravel::test]
async fn a_paused_agent_keeps_the_run_queued_and_the_firing_open(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("nora", "/r").await?;
    update!(agent {
        paused_at: laravel::now().timestamp(),
    })
    .await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    let _daemon = daemon_of(&world).await;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings.len(), 1);
    let run = runs_of(&agent).await?.remove(0);
    assert_eq!(run.status, RunStatus::Queued);
    assert_eq!(status_of(&firings[0]).await?, FiringStatus::Pending);
    assert!(status_of(&firings[0]).await?.is_open());

    Ok(())
}

#[laravel::test]
async fn an_offline_device_keeps_the_run_queued_with_its_wait_reason_and_the_firing_open(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;

    fire_due().await?;

    let run = runs_of(&agent).await?.remove(0);
    assert_eq!(
        (run.status, run.wait_reason),
        (RunStatus::Queued, Some(WaitReason::DeviceOffline))
    );
    assert_eq!(status_of(&firings_of(&routine).await?[0]).await?, FiringStatus::Pending);

    Ok(())
}

#[laravel::test]
async fn the_firing_follows_its_run_to_the_end(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    let mut daemon = daemon_of(&world).await;
    let mut statuses = Vec::new();

    for (index, result) in [FinishResult::Completed, FinishResult::Failed, FinishResult::Stopped]
        .into_iter()
        .enumerate()
    {
        due_at(&app, &routine, EIGHT_AM).await?;
        fire_due().await?;
        let firing = firings_of(&routine).await?.pop().expect("a Firing");
        assert_eq!(
            status_of(&firing).await?,
            FiringStatus::Running,
            "the Device is online: it starts at once"
        );

        run_until(&mut daemon, &format!("native-{index}"), result).await;
        statuses.push(status_of(&firing).await?);
    }

    assert_eq!(
        statuses,
        [FiringStatus::Completed, FiringStatus::Failed, FiringStatus::Stopped]
    );

    Ok(())
}

#[laravel::test]
async fn a_firing_cut_by_the_budget_in_the_middle_ends_as_stopped(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    set_agent_budget(&agent, 1_000).await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    let mut daemon = daemon_of(&world).await;
    fire_due().await?;
    let start = start(&mut daemon).await;
    let firing = firings_of(&routine).await?.remove(0);
    assert_eq!(status_of(&firing).await?, FiringStatus::Running);

    send(
        &daemon,
        start.run_id,
        1,
        RunEvent::UsageUpdated { tokens: tokens(1_200) },
    )
    .await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::RunStop { run_id: start.run_id })
    );
    send(&daemon, start.run_id, 2, finished(FinishResult::Stopped)).await;

    until(async || {
        status_of(&firing)
            .await
            .is_ok_and(|status| status == FiringStatus::StoppedByBudget)
    })
    .await;
    let run = Run::find_or_fail(start.run_id).await?;
    assert_eq!(run.cause, Some(RunCause::Budget));

    Ok(())
}

#[laravel::test]
async fn control_an_agent_without_budget_is_not_cut_and_a_due_firing_over_a_running_one_is_skipped(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;
    let mut daemon = daemon_of(&world).await;
    fire_due().await?;
    let start = start(&mut daemon).await;

    send(
        &daemon,
        start.run_id,
        1,
        RunEvent::UsageUpdated {
            tokens: tokens(5_000_000),
        },
    )
    .await;
    until(async || {
        Run::find_or_fail(start.run_id)
            .await
            .is_ok_and(|run| run.input_tokens == 5_000_000)
    })
    .await;
    assert!(!Run::find_or_fail(start.run_id).await?.stopping, "no Budget, no cut");

    due_at(&app, &routine, EIGHT_AM).await?;
    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings.len(), 2);
    assert_eq!(firings[1].outcome, Some(FiringOutcome::Skipped));
    assert_eq!(runs_of(&agent).await?.len(), 1, "a Skipped Firing is not a second Run");

    Ok(())
}

#[laravel::test]
async fn the_instructions_of_the_agent_come_before_the_routine_run_and_its_instruction(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    agent_instructions::write(&world.owner, &agent, "Responda em francês.", 0)
        .await?
        .expect("the write is valid");
    let routine = world.routine(&agent, "Resuma o dia anterior.").await?;
    due_at(&app, &routine, EIGHT_AM).await?;
    let mut daemon = daemon_of(&world).await;

    fire_due().await?;

    let input = start(&mut daemon).await.input;
    let opening = "You are @nora, running the routine \"Resumo da manhã\" in #geral.\n\
                   A schedule started this run, so no person waits for the answer. Your final text is posted in a new thread as your reply.\n\n\
                   ## Your instructions (revision 1)\n\n";
    assert!(input.starts_with(opening), "input: {input}");
    assert!(
        input.contains("before you answer.\n\n## Routine run\n\nRoutine: Resumo da manhã\n"),
        "input: {input}"
    );
    assert!(
        input.find("## Routine run") < input.find("## Instruction"),
        "input: {input}"
    );

    Ok(())
}

#[laravel::test]
async fn a_firing_of_the_maestro_without_a_device_is_dropped_with_a_notice(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    let routine = world.routine(&maestro, "Resuma.").await?;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings[0].outcome, Some(FiringOutcome::Dropped));
    assert_eq!(runs_of(&maestro).await?.len(), 0);
    let bodies: Vec<String> = notices(world.general.id)
        .await?
        .into_iter()
        .map(|message| message.body)
        .collect();
    assert_eq!(bodies, ["Um Owner ou Admin precisa ligar o maestro a um Device."]);

    Ok(())
}
