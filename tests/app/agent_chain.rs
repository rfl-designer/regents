use crate::support;

use app::actions::device_channel::Presence;
use app::events::RunUpdated;
use app::models::{Agent, BlockedMention, Channel, Message, Run, RunStatus, RunTrigger};
use laravel::event;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

async fn online_daemon(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

async fn next_run(daemon: &mut FakeDaemon) -> i64 {
    match daemon.recv().await {
        Some(ServerMessage::RunStart { run_id, .. }) => run_id,
        other => panic!("expected run.start, got {other:?}"),
    }
}

/// The daemon sends the final `text` of the `Run` and its `result`. With `expects_next`, it also waits for the
/// `run.start` that the finished `Run` caused and returns its id.
async fn finish(
    daemon: &mut FakeDaemon,
    run_id: i64,
    text: &str,
    result: FinishResult,
    expects_next: bool,
) -> Option<i64> {
    let events = [
        RunEvent::PartOpened {
            index: 0,
            part: Part::Text { text: String::new() },
        },
        RunEvent::PartClosed {
            index: 0,
            part: Part::Text { text: text.to_owned() },
        },
        RunEvent::Finished {
            result,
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
    ];
    for (index, event) in events.into_iter().enumerate() {
        daemon
            .send(DaemonMessage::Event {
                run_id,
                sequence: index as i64 + 1,
                event,
            })
            .await;
    }

    let (mut acked, mut next) = (false, None);
    while !acked || (expects_next && next.is_none()) {
        match daemon.recv().await {
            Some(ServerMessage::Ack { sequence: 3, .. }) => acked = true,
            Some(ServerMessage::RunStart { run_id, .. }) => next = Some(run_id),
            Some(_) => {}
            None => panic!("the daemon waited for the ack and the next run.start"),
        }
    }

    next
}

async fn runs_in(conversation: &Channel) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::channel_id.eq(conversation.id))
        .order_by(Run::id)
        .get()
        .await
}

async fn chain_of(conversation: &Channel) -> laravel::Result<i32> {
    Ok(Channel::find_or_fail(conversation.id).await?.agent_chain)
}

async fn root_message(world: &World, app: &Application, body: &str) -> laravel::Result<Message> {
    let response = world.say(app, &world.general, body).await;
    response.assert_status(201);

    Message::find_or_fail(response.json()["message"]["id"].as_i64().expect("a message id")).await
}

async fn reply(world: &World, app: &Application, parent: &Message, body: &str) -> TestResponse {
    let url = format!("{}/messages/{}/replies", world.channel_url(&world.general), parent.id);
    app.post(url)
        .acting_as(&world.owner)
        .json(json!({ "body": body, "client_id": laravel::str::uuid() }))
        .await
}

async fn thread_of(parent: &Message) -> laravel::Result<Channel> {
    Channel::query()
        .filter(Channel::parent_message_id.eq(parent.id))
        .first_or_fail()
        .await
}

/// Two `Agent`s whose roots do not overlap, so one `Run` never waits for the other.
async fn pair(world: &World) -> laravel::Result<(Agent, Agent)> {
    Ok((world.agent("a", "/r/a").await?, world.agent("b", "/r/b").await?))
}

#[laravel::test]
async fn a_completed_run_that_mentions_another_agent_queues_its_run_in_the_same_conversation(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (a, b) = pair(&world).await?;
    let mut daemon = online_daemon(&world).await;
    world.say(&app, &world.general, "@a revise").await.assert_status(201);
    let first = next_run(&mut daemon).await;

    let second = finish(
        &mut daemon,
        first,
        "Revisei. @b confira.",
        FinishResult::Completed,
        true,
    )
    .await
    .expect("the run of b starts");

    let run_of_b = Run::find_or_fail(second).await?;
    assert_eq!((run_of_b.agent_id, run_of_b.channel_id), (b.id, world.general.id));
    assert_eq!(Run::find_or_fail(first).await?.agent_id, a.id);
    assert_eq!(chain_of(&world.general).await?, 1);
    let trigger = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(second))
        .first_or_fail()
        .await?;
    assert_eq!(trigger.message_id, Run::find_or_fail(first).await?.message_id);

    Ok(())
}

#[laravel::test]
async fn a_run_that_does_not_complete_or_mentions_itself_or_nobody_triggers_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    pair(&world).await?;
    let mut daemon = online_daemon(&world).await;

    for (text, result) in [
        ("@b confira.", FinishResult::Failed),
        ("@b confira.", FinishResult::Stopped),
        ("@a de novo.", FinishResult::Completed),
        ("Sem menção alguma.", FinishResult::Completed),
        ("@fantasma existe?", FinishResult::Completed),
        ("`@b` e ```@b```", FinishResult::Completed),
    ] {
        world.say(&app, &world.general, "@a revise").await.assert_status(201);
        let run_id = next_run(&mut daemon).await;
        finish(&mut daemon, run_id, text, result, false).await;
    }

    let runs = runs_in(&world.general).await?;
    assert_eq!(runs.len(), 6, "only the six runs that the member asked for");
    assert!(runs.iter().all(|run| run.agent_name == "a"));
    assert_eq!(chain_of(&world.general).await?, 0);
    assert!(runs.iter().all(|run| run.blocked_mentions.0.is_empty()));

    Ok(())
}

#[laravel::test]
async fn ten_firings_in_a_thread_block_the_eleventh_until_a_member_speaks(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (a, b) = pair(&world).await?;
    let mut daemon = online_daemon(&world).await;
    let parent = root_message(&world, &app, "Raiz").await?;
    reply(&world, &app, &parent, "@a comece").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    let mut run_id = next_run(&mut daemon).await;

    for firing in 1..=10 {
        let mention = if firing % 2 == 1 { "@b" } else { "@a" };
        run_id = finish(
            &mut daemon,
            run_id,
            &format!("Passo {firing}. {mention}"),
            FinishResult::Completed,
            true,
        )
        .await
        .expect("the chain still has room");
        assert_eq!(chain_of(&thread).await?, firing);
    }
    assert_eq!(runs_in(&thread).await?.len(), 11);

    let events = event::fake();
    finish(&mut daemon, run_id, "Passo 11. @b", FinishResult::Completed, false).await;

    let runs = runs_in(&thread).await?;
    assert_eq!(runs.len(), 11, "the eleventh mention queues no run");
    let last = runs.last().expect("the last run");
    assert_eq!(last.status, RunStatus::Completed);
    let blocked = vec![BlockedMention {
        agent_id: b.id,
        name: "b".to_owned(),
    }];
    assert_eq!(last.blocked_mentions.0, blocked);
    assert_eq!(chain_of(&thread).await?, 10);
    events.assert_dispatched_where::<RunUpdated>(|event| {
        event.payload.id == last.id && event.payload.blocked_mentions == blocked
    });
    assert_eq!(chain_of(&world.general).await?, 0, "the root keeps its own chain");

    reply(&world, &app, &parent, "@a continue").await.assert_status(201);
    assert_eq!(chain_of(&thread).await?, 0);
    let resumed = next_run(&mut daemon).await;
    assert_eq!(Run::find_or_fail(resumed).await?.agent_id, a.id);
    finish(&mut daemon, resumed, "Voltei. @b", FinishResult::Completed, true)
        .await
        .expect("the member message freed the chain");
    assert_eq!(chain_of(&thread).await?, 1);
    assert_eq!(runs_in(&thread).await?.len(), 13);

    Ok(())
}

#[laravel::test]
async fn the_chain_of_the_root_does_not_count_the_chain_of_its_thread(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    pair(&world).await?;
    let mut daemon = online_daemon(&world).await;
    let parent = root_message(&world, &app, "Raiz").await?;
    reply(&world, &app, &parent, "@a no fio").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    let in_thread = next_run(&mut daemon).await;
    let answered = finish(&mut daemon, in_thread, "@b veja", FinishResult::Completed, true)
        .await
        .expect("the run of b starts");
    finish(&mut daemon, answered, "Visto.", FinishResult::Completed, false).await;
    assert_eq!((chain_of(&world.general).await?, chain_of(&thread).await?), (0, 1));

    world.say(&app, &world.general, "@a na raiz").await.assert_status(201);
    let in_root = next_run(&mut daemon).await;
    finish(&mut daemon, in_root, "@b veja", FinishResult::Completed, true).await;

    assert_eq!((chain_of(&world.general).await?, chain_of(&thread).await?), (1, 1));

    Ok(())
}

#[laravel::test]
async fn a_mention_that_joins_a_queued_run_counts_in_the_chain(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let a = world.agent("a", "/r").await?;
    let b = world.agent("b", "/r").await?;
    let mut daemon = online_daemon(&world).await;
    world
        .say(&app, &world.general, "@a @b revisem")
        .await
        .assert_status(201);
    let first = next_run(&mut daemon).await;
    let waiting = Run::query()
        .filter(Run::agent_id.eq(b.id) & Run::status.eq(RunStatus::Queued))
        .first_or_fail()
        .await?;

    finish(&mut daemon, first, "Pronto. @b", FinishResult::Completed, true).await;

    assert_eq!(Run::query().filter(Run::agent_id.eq(b.id)).count().await?, 1);
    assert_eq!(
        RunTrigger::query()
            .filter(RunTrigger::run_id.eq(waiting.id))
            .count()
            .await?,
        2
    );
    assert_eq!(chain_of(&world.general).await?, 1);
    assert_eq!(Run::find_or_fail(first).await?.agent_id, a.id);

    Ok(())
}
