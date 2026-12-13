use crate::support;

use app::actions::boards::create_board;
use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::members::remove_member;
use app::actions::notification_levels::choose;
use app::actions::push_notifications::subscribe;
use app::actions::read_markers::advance;
use app::actions::run_alerts::{notify_run_end, unread_ends};
use app::actions::tasks::{create_task, move_task};
use app::models::{
    Agent, Board, BoardColumn, Member, MemberRole, Message, NotificationLevel, Run, RunCause, RunStatus, RunTrigger,
    User,
};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::{db, queue, str, task};
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use serde_json::Value;
use support::browser::Browser;
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

struct Person {
    user: User,
    member: Member,
    browser: Browser,
}

fn endpoint(name: &str) -> String {
    format!("https://push.test/send/{name}")
}

fn requests_to(sent: &[Request], name: &str) -> Vec<Request> {
    let target = endpoint(name);
    sent.iter().filter(|request| request.url() == target).cloned().collect()
}

async fn person(world: &World, name: &'static str) -> laravel::Result<Person> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;
    let browser = Browser::new();
    subscribe(&user, &endpoint(name), &browser.p256dh, &browser.auth, "Chrome no Mac").await?;

    Ok(Person { user, member, browser })
}

/// `talker` mentions `@revisor` in `general`: the `Device` is offline, so the `Run` stays `Queued`.
async fn asked_by(app: &Application, world: &World, talker: &User) -> laravel::Result<Run> {
    let agent = match Agent::query().filter(Agent::name.eq("revisor")).first().await? {
        Some(agent) => agent,
        None => world.agent("revisor", "/r").await?,
    };
    world
        .say_as(app, talker, &world.general, "@revisor oi", str::uuid())
        .await
        .assert_status(201);

    Run::query()
        .filter(Run::agent_id.eq(agent.id))
        .order_by(Run::id.desc())
        .first_or_fail()
        .await
}

async fn ended(run: &Run, status: RunStatus, cause: Option<RunCause>) -> laravel::Result<Run> {
    let mut run = Run::find_or_fail(run.id).await?;
    update!(run {
        status: status,
        cause: cause,
        finished_at: laravel::now(),
    })
    .await?;

    Ok(run)
}

#[laravel::test]
async fn a_run_that_fails_tells_the_author_of_the_trigger_at_once_and_nobody_else(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let talker = person(&world, "talker").await?;
    person(&world, "bystander").await?;
    subscribe(
        &world.owner,
        &endpoint("owner"),
        &Browser::new().p256dh,
        &Browser::new().auth,
        "Chrome",
    )
    .await?;
    let run = asked_by(&app, &world, &talker.user).await?;

    ended(&run, RunStatus::Failed, None).await?;
    notify_run_end(run.id).await?;

    assert_eq!(requests_to(&http.sent(), "talker").len(), 1);
    assert_eq!(requests_to(&http.sent(), "bystander").len(), 0);
    assert_eq!(requests_to(&http.sent(), "owner").len(), 0);
    let request = &requests_to(&http.sent(), "talker")[0];
    assert_eq!(request.header("urgency"), Some("high"));
    let notice: Value = serde_json::from_str(&talker.browser.read(request.body())).unwrap();
    assert_eq!(notice["title"], "@revisor falhou");
    assert_eq!(notice["body"], "Orquestra · #geral");
    assert_eq!(notice["tag"], format!("channel-{}", world.general.id));

    Ok(())
}

#[laravel::test]
async fn only_failed_interrupted_and_budget_stops_tell_anyone(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let talker = person(&world, "talker").await?;
    let run = asked_by(&app, &world, &talker.user).await?;

    let cases = [
        (RunStatus::Failed, None, 1),
        (RunStatus::Interrupted, Some(RunCause::ProcessLost), 1),
        (RunStatus::Interrupted, Some(RunCause::DeviceAway), 1),
        (RunStatus::Stopped, Some(RunCause::Budget), 1),
        (RunStatus::Stopped, Some(RunCause::Member), 0),
        (RunStatus::Stopped, Some(RunCause::TaskMoved), 0),
        (RunStatus::Completed, None, 0),
    ];
    for (status, cause, expected) in cases {
        let before = requests_to(&http.sent(), "talker").len();
        ended(&run, status, cause).await?;
        notify_run_end(run.id).await?;

        assert_eq!(
            requests_to(&http.sent(), "talker").len() - before,
            expected,
            "{status:?} {cause:?}"
        );
    }

    Ok(())
}

#[laravel::test]
async fn the_push_ignores_the_notification_level_but_not_the_do_not_disturb(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let mut talker = person(&world, "talker").await?;
    choose(&talker.member, &world.general, NotificationLevel::Nothing).await?;
    let run = asked_by(&app, &world, &talker.user).await?;
    ended(&run, RunStatus::Failed, None).await?;

    notify_run_end(run.id).await?;
    assert_eq!(
        requests_to(&http.sent(), "talker").len(),
        1,
        "Nothing does not silence it"
    );

    update!(talker.user {
        dnd_until: laravel::now().timestamp() + 1.hours()
    })
    .await?;
    notify_run_end(run.id).await?;
    assert_eq!(
        requests_to(&http.sent(), "talker").len(),
        1,
        "the DoNotDisturb holds it"
    );

    Ok(())
}

#[laravel::test]
async fn nobody_is_told_once_the_read_marker_passed_the_reply_or_the_member_left(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (watching, leaving) = (person(&world, "watching").await?, person(&world, "leaving").await?);

    let run = asked_by(&app, &world, &watching.user).await?;
    ended(&run, RunStatus::Failed, None).await?;
    let reply = Message::find_or_fail(run.message_id).await?;
    advance(&watching.member, &world.general, &reply).await?;
    notify_run_end(run.id).await?;
    assert_eq!(
        requests_to(&http.sent(), "watching").len(),
        0,
        "the author already reads it"
    );

    let run = asked_by(&app, &world, &leaving.user).await?;
    ended(&run, RunStatus::Failed, None).await?;
    remove_member(&world.owner, &leaving.member)
        .await
        .expect("the member leaves");
    notify_run_end(run.id).await?;
    assert_eq!(
        requests_to(&http.sent(), "leaving").len(),
        0,
        "a removed member gets nothing"
    );

    Ok(())
}

#[laravel::test]
async fn a_marker_that_passed_the_empty_reply_before_the_run_failed_still_tells_the_author(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let talker = person(&world, "talker").await?;
    let run = asked_by(&app, &world, &talker.user).await?;
    let reply = Message::find_or_fail(run.message_id).await?;
    // The conversation was open when the Run started: the browser moved the marker past the reply, still empty.
    advance(&talker.member, &world.general, &reply).await?;

    let run = ended(&run, RunStatus::Failed, None).await?;
    notify_run_end(run.id).await?;

    assert_eq!(requests_to(&http.sent(), "talker").len(), 1);
    let listed = unread_ends(&talker.member).await?;
    assert_eq!(listed.iter().map(|run| run.id).collect::<Vec<_>>(), vec![run.id]);

    Ok(())
}

/// A `Run` of `agent` in the thread of the chain that `first` started: the trigger is `by`, a `Message` of an `Agent`.
async fn chained(world: &World, first: &Run) -> laravel::Result<Run> {
    let other = world.agent("segundo", "/r").await?;
    let (first_agent, first_id) = (first.agent_id, first.id);
    let other_id = other.id;
    let relay = create!(Message {
        channel_id: world.general.id,
        agent_id: first_agent,
        sequence: 90,
        body: "@segundo veja",
    })
    .await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: other_id,
        sequence: 91,
        body: "",
    })
    .await?;
    let run = Run::factory()
        .for_(Run::agent, &other)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &reply)
        .state(move |run, _| run.status(RunStatus::Failed).cascade_id(first_id))
        .create()
        .await?;
    create!(RunTrigger {
        run_id: run.id,
        message_id: relay.id,
    })
    .await?;

    Ok(run)
}

#[laravel::test]
async fn the_end_of_a_chain_run_goes_to_the_person_who_started_the_chain(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let talker = person(&world, "talker").await?;
    person(&world, "other").await?;
    let first = asked_by(&app, &world, &talker.user).await?;
    let second = chained(&world, &first).await?;

    notify_run_end(second.id).await?;

    assert_eq!(requests_to(&http.sent(), "talker").len(), 1);
    assert_eq!(requests_to(&http.sent(), "other").len(), 0);

    Ok(())
}

#[laravel::test]
async fn a_routine_run_has_no_origin_and_tells_nobody(_app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    person(&world, "talker").await?;
    let agent = world.agent("revisor", "/r").await?;
    let routine = world.routine(&agent, "resuma").await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 50,
        body: "",
    })
    .await?;
    let run = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &reply)
        .state(move |run, _| run.status(RunStatus::Failed).routine_id(routine.id))
        .create()
        .await?;

    notify_run_end(run.id).await?;

    assert!(http.sent().is_empty());

    Ok(())
}

/// The `Run` of a `Task` thread that an `Agent` handed over: its trigger is a `Message` of the previous `Agent`.
async fn handed_over(world: &World, task_channel_id: i64, entry: i32) -> laravel::Result<Run> {
    let agent = world.agent("revisor", "/r").await?;
    let thread = app::models::Channel::find_or_fail(task_channel_id).await?;
    let relay = create!(Message {
        channel_id: thread.id,
        agent_id: agent.id,
        sequence: 100,
        body: "Passou",
    })
    .await?;
    let reply = create!(Message {
        channel_id: thread.id,
        agent_id: agent.id,
        sequence: 101,
        body: "",
    })
    .await?;
    let run = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &thread)
        .for_(Run::message, &reply)
        .state(move |run, _| run.status(RunStatus::Failed).task_entry(entry))
        .create()
        .await?;
    create!(RunTrigger {
        run_id: run.id,
        message_id: relay.id,
    })
    .await?;

    Ok(run)
}

async fn board_with_two_columns(world: &World) -> laravel::Result<(Board, BoardColumn, BoardColumn)> {
    let board = create_board(&world.general).await?;
    let columns = BoardColumn::query()
        .filter(BoardColumn::board_id.eq(board.id))
        .order_by(BoardColumn::position)
        .get()
        .await?;

    Ok((board, columns[0].clone(), columns[1].clone()))
}

#[laravel::test]
async fn a_task_run_goes_to_who_moved_the_task_last_or_else_who_created_it(_app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (creator, mover) = (person(&world, "creator").await?, person(&world, "mover").await?);
    let (_, backlog, done) = board_with_two_columns(&world).await?;
    let task = create_task(&creator.member, &world.general, &backlog, "Tarefa", "descrição", None).await?;
    let run = handed_over(&world, task.channel_id, task.entry).await?;

    notify_run_end(run.id).await?;
    assert_eq!(
        requests_to(&http.sent(), "creator").len(),
        1,
        "no move yet: who created it"
    );

    move_task(&mover.member, &task, done.id, None).await.expect("the move");
    notify_run_end(run.id).await?;
    assert_eq!(requests_to(&http.sent(), "mover").len(), 1, "who moved it last");
    assert_eq!(requests_to(&http.sent(), "creator").len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_daemon_that_reports_a_failure_makes_the_push_without_a_second_call(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let talker = person(&world, "talker").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world.agent("revisor", "/r").await?;
    world
        .say_as(&app, &talker.user, &world.general, "@revisor oi", str::uuid())
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };

    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence: 1,
            event: RunEvent::Finished {
                result: FinishResult::Failed,
                exit_code: Some(1),
                error: Some("boom".to_owned()),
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
    daemon.recv().await.expect("the server acks the end");
    // The ack leaves when the end is saved; the push job runs after the commit, so it may land a moment later.
    task::timeout(2.seconds(), async {
        while requests_to(&http.sent(), "talker").is_empty() {
            task::sleep(20.milliseconds()).await;
        }
    })
    .await
    .expect("the push should leave within 2 s of the end");

    assert_eq!(requests_to(&http.sent(), "talker").len(), 1);
    assert_eq!(Run::find_or_fail(run_id).await?.status, RunStatus::Failed);

    Ok(())
}
