use crate::support;

use app::actions::channels::{join_channel, leave_channel};
use app::actions::device_channel::Presence;
use app::actions::members::remove_member;
use app::actions::message_pushes::schedule_pushes;
use app::actions::notification_levels::{MuteFor, choose, mute};
use app::actions::push_notifications::subscribe;
use app::actions::read_markers::advance;
use app::jobs::PushMessage;
use app::models::{Channel, Member, MemberRole, Message, NotificationLevel, User};
use laravel::http::client::{self, Request};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use laravel::{db, queue};
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use serde_json::Value;
use support::browser::Browser;
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

use NotificationLevel::{All, Mentions, Nothing};

struct Reader {
    user: User,
    member: Member,
    browser: Browser,
}

async fn reader(world: &World, name: &'static str) -> laravel::Result<Reader> {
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

    Ok(Reader { user, member, browser })
}

fn endpoint(name: &str) -> String {
    format!("https://push.test/send/{name}")
}

fn requests_to(sent: &[Request], name: &str) -> Vec<Request> {
    let target = endpoint(name);
    sent.iter().filter(|request| request.url() == target).cloned().collect()
}

/// What the owner says in `general`, and the `Message` that results.
async fn said(world: &World, app: &Application, body: &str) -> laravel::Result<Message> {
    let response = world.say(app, &world.general, body).await;
    response.assert_status(201);

    Message::find_or_fail(response.json()["message"]["id"].as_i64().expect("a message id")).await
}

async fn run(app: &Application, message: &Message, reader: &Reader) {
    app.job(PushMessage {
        message_id: message.id,
        member_id: reader.member.id,
    })
    .await
    .assert_succeeded();
}

#[laravel::test]
async fn a_message_queues_a_push_after_60_seconds_for_each_reader_the_level_picks(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let world = world().await?;
    let (bia, caio, dora) = (
        reader(&world, "Bia").await?,
        reader(&world, "Caio").await?,
        reader(&world, "Dora").await?,
    );
    choose(&bia.member, &world.general, All).await?;
    choose(&dora.member, &world.general, Nothing).await?;
    let _ = caio;

    let message = said(&world, &app, "bom dia").await?;

    queue.assert_pushed_times::<PushMessage>(1);
    queue.assert_pushed_where::<PushMessage>(|job| {
        job.message_id == message.id && job.member_id == bia.member.id && job.delay() == 60.seconds()
    });

    Ok(())
}

#[laravel::test]
async fn a_member_without_latin_letters_in_the_name_is_mentioned_by_the_handle_the_composer_shows(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake().only::<PushMessage>();
    let world = world().await?;
    let user = User::factory()
        .state(|user, _| user.name("李雷").email("li.lei@example.test"))
        .create()
        .await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.members.0.handle", "li-lei");

    let message = said(&world, &app, "oi @li-lei").await?;

    queue.assert_pushed_times::<PushMessage>(1);
    queue.assert_pushed_where::<PushMessage>(|job| job.message_id == message.id && job.member_id == member.id);

    Ok(())
}

#[laravel::test]
async fn a_mention_by_handle_reaches_every_member_with_it_and_an_agent_mention_reaches_no_person(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let world = world().await?;
    let (ana_demo, other_ana) = (reader(&world, "Ana Demo").await?, reader(&world, "Ána  Demo").await?);
    let caio = reader(&world, "Caio").await?;
    let agent = world.agent("caio", "/r").await?;

    let both = said(&world, &app, "olha @ana-demo").await?;
    queue.assert_pushed_times::<PushMessage>(2);
    for reader in [&ana_demo, &other_ana] {
        queue.assert_pushed_where::<PushMessage>(|job| job.message_id == both.id && job.member_id == reader.member.id);
    }

    // The `Agent` named like the handle runs, and the `Member` is mentioned too.
    let named = said(&world, &app, "@caio vem").await?;
    queue.assert_pushed_where::<PushMessage>(|job| job.message_id == named.id && job.member_id == caio.member.id);
    assert_eq!(support::world::runs_of(&agent).await?.len(), 1);

    let other = world.agent("revisor", "/r").await?;
    let before = 3;
    said(&world, &app, "@revisor olha isto").await?;
    queue.assert_pushed_times::<PushMessage>(before);
    assert_eq!(support::world::runs_of(&other).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn the_push_leaves_after_the_delay_with_who_where_and_the_first_letters(app: Application) -> laravel::Result<()> {
    let queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let bia = reader(&world, "Bia").await?;
    choose(&bia.member, &world.general, All).await?;
    let message = said(&world, &app, "bom dia\nsegunda linha").await?;
    assert!(
        requests_to(&http.sent(), "Bia").is_empty(),
        "nothing leaves before the delay"
    );
    queue.assert_pushed_times::<PushMessage>(1);

    run(&app, &message, &bia).await;

    let [request] = requests_to(&http.sent(), "Bia").try_into().expect("one push");
    assert_eq!(request.header("urgency"), Some("normal"));
    assert_eq!(request.header("ttl"), Some("86400"));
    let topic = format!("channel-{}", world.general.id);
    assert_eq!(request.header("topic"), Some(topic.as_str()));
    let notice: Value = serde_json::from_str(&bia.browser.read(request.body())).unwrap();
    assert_eq!(notice["title"], format!("Ana em #{}", world.general.name));
    assert_eq!(notice["body"], "Orquestra: bom dia");
    assert_eq!(notice["tag"], topic);
    assert_eq!(notice["urgent"], false);
    assert_eq!(
        notice["url"],
        format!("{}#message-{}", world.channel_url(&world.general), message.id)
    );

    Ok(())
}

#[laravel::test]
async fn with_the_preview_hidden_the_push_only_says_a_message_came(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let bia = reader(&world, "Bia").await?;
    choose(&bia.member, &world.general, All).await?;
    let mut user = bia.user.clone();
    update!(user { hide_preview: true }).await?;
    let message = said(&world, &app, "segredo do projeto").await?;

    run(&app, &message, &bia).await;

    let [request] = requests_to(&http.sent(), "Bia").try_into().expect("one push");
    let text = bia.browser.read(request.body());
    let notice: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(notice["title"], format!("Nova mensagem em #{}", world.general.name));
    assert_eq!(notice["body"], "");
    assert!(!text.contains("segredo") && !text.contains("Orquestra") && !text.contains("Ana"));

    Ok(())
}

#[laravel::test]
async fn the_push_gives_up_when_the_reader_got_there_first_or_is_the_author(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (bia, caio) = (reader(&world, "Bia").await?, reader(&world, "Caio").await?);
    choose(&bia.member, &world.general, All).await?;
    choose(&caio.member, &world.general, All).await?;
    let message = said(&world, &app, "bom dia").await?;

    advance(&bia.member, &world.general, &message).await?;
    run(&app, &message, &bia).await;
    app.job(PushMessage {
        message_id: message.id,
        member_id: world.member.id,
    })
    .await
    .assert_succeeded();
    assert!(requests_to(&http.sent(), "Bia").is_empty(), "read before the delay");
    assert_eq!(http.sent().len(), 0, "the author gets none");

    run(&app, &message, &caio).await;
    assert_eq!(
        requests_to(&http.sent(), "Caio").len(),
        1,
        "who did not read still gets it"
    );

    Ok(())
}

#[laravel::test]
async fn the_push_is_decided_again_with_the_level_of_now(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (bia, caio) = (reader(&world, "Bia").await?, reader(&world, "Caio").await?);
    choose(&bia.member, &world.general, All).await?;
    choose(&caio.member, &world.general, Mentions).await?;
    let message = said(&world, &app, "sem menção").await?;
    let mentioning = said(&world, &app, "oi @caio").await?;

    choose(&bia.member, &world.general, Nothing).await?;
    run(&app, &message, &bia).await;
    run(&app, &message, &caio).await;
    assert_eq!(
        http.sent().len(),
        0,
        "Nada, and Menções without a mention, send nothing"
    );

    run(&app, &mentioning, &caio).await;
    assert_eq!(
        requests_to(&http.sent(), "Caio").len(),
        1,
        "Menções with a mention sends"
    );

    Ok(())
}

#[laravel::test]
async fn a_message_of_an_agent_counts_as_one_of_a_person_and_its_mention_does_not_alert_one(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (bia, caio) = (reader(&world, "Bia").await?, reader(&world, "Caio").await?);
    choose(&bia.member, &world.general, All).await?;
    let agent = world.agent("revisor", "/r").await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 1,
        body: "revisei, @revisor terminou",
    })
    .await?;

    schedule_pushes(&reply).await?;

    queue.assert_pushed_times::<PushMessage>(1);
    queue.assert_pushed_where::<PushMessage>(|job| job.member_id == bia.member.id);
    run(&app, &reply, &bia).await;
    run(&app, &reply, &caio).await;
    let [request] = requests_to(&http.sent(), "Bia").try_into().expect("one push");
    let notice: Value = serde_json::from_str(&bia.browser.read(request.body())).unwrap();
    assert_eq!(notice["title"], format!("@revisor em #{}", world.general.name));
    assert!(notice.get("actions").is_none() && notice.get("decision_url").is_none());
    assert!(requests_to(&http.sent(), "Caio").is_empty());

    Ok(())
}

#[laravel::test]
async fn the_same_message_reaches_one_member_with_all_and_nobody_who_cannot_or_must_not_get_it(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let secret = {
        let channel = Channel::factory()
            .for_(Channel::workspace, &world.workspace)
            .private()
            .create()
            .await?;
        db::transaction(async |tx| join_channel(tx, &world.member, &channel).await).await?;
        channel
    };
    let (listening, muted, gone, resting, outsider) = (
        reader(&world, "Todas").await?,
        reader(&world, "Nada").await?,
        reader(&world, "Removido").await?,
        reader(&world, "Descanso").await?,
        reader(&world, "Fora").await?,
    );
    for reader in [&listening, &muted, &gone, &resting] {
        db::transaction(async |tx| join_channel(tx, &reader.member, &secret).await).await?;
        choose(&reader.member, &secret, All).await?;
    }
    choose(&muted.member, &secret, Nothing).await?;
    let mut sleeping = resting.user.clone();
    update!(sleeping {
        dnd_until: laravel::now() + 1.hours()
    })
    .await?;
    let message = {
        let response = world.say(&app, &secret, "plano secreto do projeto").await;
        response.assert_status(201);
        Message::find_or_fail(response.json()["message"]["id"].as_i64().expect("a message id")).await?
    };
    remove_member(&world.owner, &gone.member)
        .await
        .expect("the member leaves the workspace");
    queue.assert_pushed_times::<PushMessage>(3);

    // The job decides on its own, whoever the queue handed it to.
    for reader in [&listening, &muted, &gone, &resting, &outsider] {
        run(&app, &message, reader).await;
    }

    assert_eq!(requests_to(&http.sent(), "Todas").len(), 1);
    assert_eq!(
        http.sent().len(),
        1,
        "nothing for Nada, the removed, Não perturbe or the outsider"
    );

    Ok(())
}

#[laravel::test]
async fn the_same_job_twice_sends_pushes_the_push_service_folds_into_one(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let bia = reader(&world, "Bia").await?;
    choose(&bia.member, &world.general, All).await?;
    let message = said(&world, &app, "bom dia").await?;

    run(&app, &message, &bia).await;
    run(&app, &message, &bia).await;

    let sent = requests_to(&http.sent(), "Bia");
    assert_eq!(sent.len(), 2);
    assert_eq!(
        sent[0].header("topic"),
        sent[1].header("topic"),
        "one topic replaces the first"
    );

    Ok(())
}

#[laravel::test]
async fn the_final_text_of_an_agent_run_pushes_to_the_readers_who_want_it(app: Application) -> laravel::Result<()> {
    let queue = queue::fake().only::<PushMessage>();
    let world = world().await?;
    let bia = reader(&world, "Bia").await?;
    choose(&bia.member, &world.general, All).await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    said(&world, &app, "@revisor oi").await?;
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    queue.assert_pushed_times::<PushMessage>(1);

    for (index, event) in [
        RunEvent::PartOpened {
            index: 0,
            part: Part::Text { text: String::new() },
        },
        RunEvent::PartClosed {
            index: 0,
            part: Part::Text {
                text: "revisei tudo".to_owned(),
            },
        },
        RunEvent::Finished {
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
    ]
    .into_iter()
    .enumerate()
    {
        daemon
            .send(DaemonMessage::Event {
                run_id,
                sequence: index as i64 + 1,
                event,
            })
            .await;
    }
    while !matches!(daemon.recv().await, Some(ServerMessage::Ack { sequence: 3, .. })) {}

    queue.assert_pushed_times::<PushMessage>(2);
    let reply = Message::query()
        .filter(Message::agent_id.is_not_null())
        .first_or_fail()
        .await?;
    assert_eq!(reply.body, "revisei tudo");
    queue.assert_pushed_where::<PushMessage>(|job| job.message_id == reply.id && job.member_id == bia.member.id);

    Ok(())
}

#[laravel::test]
async fn a_marker_that_passed_the_empty_reply_before_the_run_ended_still_gets_the_push(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake().only::<PushMessage>();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let bia = reader(&world, "Bia").await?;
    choose(&bia.member, &world.general, All).await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    said(&world, &app, "@revisor oi").await?;
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let reply = Message::query()
        .filter(Message::agent_id.is_not_null())
        .first_or_fail()
        .await?;
    // The conversation is open when the Run starts: the browser moves the marker past the reply, still empty.
    advance(&bia.member, &world.general, &reply).await?;

    for (index, event) in [
        RunEvent::PartClosed {
            index: 0,
            part: Part::Text {
                text: "revisei tudo".to_owned(),
            },
        },
        RunEvent::Finished {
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
    ]
    .into_iter()
    .enumerate()
    {
        daemon
            .send(DaemonMessage::Event {
                run_id,
                sequence: index as i64 + 1,
                event,
            })
            .await;
    }
    while !matches!(daemon.recv().await, Some(ServerMessage::Ack { sequence: 2, .. })) {}

    run(&app, &reply, &bia).await;
    assert_eq!(
        requests_to(&http.sent(), "Bia").len(),
        1,
        "the text came after the marker"
    );

    advance(&bia.member, &world.general, &reply).await?;
    run(&app, &reply, &bia).await;
    assert_eq!(
        requests_to(&http.sent(), "Bia").len(),
        1,
        "read after the end, no second push"
    );

    Ok(())
}

#[laravel::test]
async fn a_muted_reader_gets_no_push_until_the_mute_ends_and_the_others_still_do(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let (bia, caio) = (reader(&world, "Bia").await?, reader(&world, "Caio").await?);
    choose(&bia.member, &world.general, All).await?;
    choose(&caio.member, &world.general, All).await?;
    mute(&bia.member, &world.general, Some(MuteFor::OneHour)).await?;
    let message = said(&world, &app, "oi @bia").await?;

    run(&app, &message, &bia).await;
    run(&app, &message, &caio).await;
    assert_eq!(requests_to(&http.sent(), "Bia").len(), 0, "muted for an hour");
    assert_eq!(
        requests_to(&http.sent(), "Caio").len(),
        1,
        "the other reader is not muted"
    );

    app.travel(61.minutes());
    run(&app, &message, &bia).await;
    assert_eq!(
        requests_to(&http.sent(), "Bia").len(),
        1,
        "the mute ended: the default Menções lets the mention through"
    );

    Ok(())
}

#[laravel::test]
async fn a_reader_who_left_the_channel_before_the_delay_gets_no_push(app: Application) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let bia = reader(&world, "Bia").await?;
    choose(&bia.member, &world.general, All).await?;
    let message = said(&world, &app, "bom dia").await?;

    leave_channel(&bia.member, &world.general).await?;
    run(&app, &message, &bia).await;

    assert_eq!(http.sent().len(), 0, "no longer in the Channel, still an active Member");

    Ok(())
}

#[laravel::test]
async fn the_push_carries_the_attention_total_the_shell_shows_for_the_app_badge(
    app: Application,
) -> laravel::Result<()> {
    let _queue = queue::fake();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let caio = reader(&world, "Caio").await?;
    choose(&caio.member, &world.general, Mentions).await?;
    let mentioning = said(&world, &app, "oi @caio").await?;

    run(&app, &mentioning, &caio).await;

    let [request] = requests_to(&http.sent(), "Caio").try_into().expect("one push");
    let notice: Value = serde_json::from_str(&caio.browser.read(request.body())).unwrap();
    assert_eq!(notice["attention_total"], 1);
    app.get(world.channel_url(&world.general))
        .acting_as(&caio.user)
        .await
        .assert_inertia()
        .equals("shell.attention_total", 1);

    Ok(())
}
