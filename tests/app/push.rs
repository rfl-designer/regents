use crate::support;

use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::members::remove_member;
use app::actions::push_notifications::{Notice, Outgoing, notify_approval, notify_user, remind_due, subscribe};
use app::jobs::PushApproval;
use app::models::{
    ApprovalRequest, ApprovalState, Channel, ChannelVisibility, DeviceGrant, Member, MemberRole, PushSubscription, Run,
    User, VapidSecret,
};
use app::services::web_push::VapidKey;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use laravel::http::client::{self, Request};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::{db, queue, str};
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, RunEvent};
use serde_json::Value;
use support::browser::Browser;
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

/// A `Run` of `revisor` that the daemon started, in `channel`, where `talker` mentioned the `Agent`.
struct Live {
    world: World,
    daemon: FakeDaemon,
    run: Run,
    sequence: i64,
}

async fn live(app: &Application, world: World, channel: &Channel, talker: &User) -> laravel::Result<Live> {
    let agent = world.agent_outside("revisor", "/r").await?;
    world.enroll(channel, &agent).await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world
        .say_as(app, talker, channel, "@revisor oi", str::uuid())
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };

    Ok(Live {
        world,
        daemon,
        run: Run::find_or_fail(run_id).await?,
        sequence: 0,
    })
}

impl Live {
    async fn ask(&mut self, key: &str) -> laravel::Result<ApprovalRequest> {
        self.ask_to(
            key,
            ApprovalAction::Command {
                command: "git push".to_owned(),
            },
        )
        .await
    }

    async fn ask_to(&mut self, key: &str, action: ApprovalAction) -> laravel::Result<ApprovalRequest> {
        self.sequence += 1;
        self.daemon
            .send(DaemonMessage::Event {
                run_id: self.run.id,
                sequence: self.sequence,
                event: RunEvent::ApprovalRequested(ApprovalAsk {
                    key: key.to_owned(),
                    part: Some(0),
                    action,
                    reason: None,
                    session_rules: Vec::new(),
                }),
            })
            .await;
        self.daemon.recv().await.expect("the server acks the event");

        ApprovalRequest::query()
            .filter(ApprovalRequest::run_id.eq(self.run.id) & ApprovalRequest::key.eq(key))
            .first_or_fail()
            .await
    }
}

async fn member_of(world: &World, channel: &Channel) -> laravel::Result<(Member, User)> {
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, channel).await).await?;
    let user = User::find_or_fail(member.user_id).await?;

    Ok((member, user))
}

async fn unlock(world: &World) -> laravel::Result<()> {
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant {
        approvals_locked: false
    })
    .await?;

    Ok(())
}

fn endpoint(name: &str) -> String {
    format!("https://push.test/send/{name}")
}

/// `user` takes a push subscription at `push.test/send/<name>`.
async fn browser_of(user: &User, name: &str) -> laravel::Result<Browser> {
    let browser = Browser::new();
    subscribe(user, &endpoint(name), &browser.p256dh, &browser.auth, "Chrome no Mac").await?;

    Ok(browser)
}

fn requests_to(sent: &[Request], name: &str) -> Vec<Request> {
    let target = endpoint(name);
    sent.iter().filter(|request| request.url() == target).cloned().collect()
}

#[laravel::test]
async fn with_the_lock_on_only_the_device_owner_gets_the_push(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let (_, talker) = member_of(&world, &general).await?;
    let (_, bystander) = member_of(&world, &general).await?;
    browser_of(&world.owner, "owner").await?;
    browser_of(&talker, "talker").await?;
    browser_of(&bystander, "bystander").await?;
    let mut live = live(&app, world, &general, &talker).await?;

    live.ask("call-1").await?;

    assert_eq!(requests_to(&http.sent(), "owner").len(), 1);
    assert_eq!(requests_to(&http.sent(), "talker").len(), 0);
    assert_eq!(requests_to(&http.sent(), "bystander").len(), 0);

    Ok(())
}

#[laravel::test]
async fn with_the_lock_off_the_device_owner_and_the_origin_get_the_push_and_nobody_else(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    unlock(&world).await?;
    let general = world.general.clone();
    let (_, talker) = member_of(&world, &general).await?;
    let (_, bystander) = member_of(&world, &general).await?;
    browser_of(&world.owner, "owner").await?;
    browser_of(&talker, "talker").await?;
    browser_of(&bystander, "bystander").await?;
    let mut live = live(&app, world, &general, &talker).await?;

    live.ask("call-1").await?;

    assert_eq!(requests_to(&http.sent(), "owner").len(), 1);
    assert_eq!(requests_to(&http.sent(), "talker").len(), 1);
    assert_eq!(requests_to(&http.sent(), "bystander").len(), 0);

    Ok(())
}

#[laravel::test]
async fn the_owner_who_talks_gets_one_push_per_browser(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    unlock(&world).await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    browser_of(&owner, "mac").await?;
    browser_of(&owner, "phone").await?;
    let mut live = live(&app, world, &general, &owner).await?;

    live.ask("call-1").await?;

    assert_eq!(
        (
            requests_to(&http.sent(), "mac").len(),
            requests_to(&http.sent(), "phone").len()
        ),
        (1, 1)
    );

    Ok(())
}

#[laravel::test]
async fn the_browser_reads_the_approval_with_the_title_body_tag_and_url(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    let browser = browser_of(&owner, "owner").await?;
    let mut live = live(&app, world, &general, &owner).await?;

    let approval = live.ask("call-1").await?;

    let [request] = requests_to(&http.sent(), "owner").try_into().expect("one push");
    assert_eq!(request.header("urgency"), Some("high"));
    assert_eq!(request.header("ttl"), Some("1800"));
    assert_eq!(
        request.header("topic"),
        Some(format!("approval-{}", approval.id).as_str())
    );
    assert_eq!(request.header("content-encoding"), Some("aes128gcm"));
    assert!(
        request
            .header("authorization")
            .is_some_and(|value| value.starts_with("vapid t="))
    );
    let notice: Value = serde_json::from_str(&browser.read(request.body())).unwrap();
    assert_eq!(notice["title"], "@revisor quer rodar git push");
    assert_eq!(
        notice["body"],
        format!("Orquestra · #{} · expira em 30 min", live.world.general.name)
    );
    assert_eq!(notice["tag"], format!("approval-{}", approval.id));
    assert_eq!(
        notice["url"],
        format!(
            "/workspaces/{}/channels/{}#approval-{}",
            live.world.workspace.id, live.world.general.id, approval.id
        )
    );
    assert_eq!(notice["urgent"], true);
    assert!(notice["at"].is_string());

    Ok(())
}

#[laravel::test]
async fn an_owner_outside_the_channel_opens_the_drawer_of_the_workspace(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let elsewhere = {
        let channel = Channel::factory()
            .for_(Channel::workspace, &world.workspace)
            .create()
            .await?;
        // The owner of the `Device` does not take part in it.
        channel
    };
    let (_, talker) = member_of(&world, &elsewhere).await?;
    let browser = browser_of(&world.owner, "owner").await?;
    let mut live = live(&app, world, &elsewhere, &talker).await?;

    let approval = live.ask("call-1").await?;

    let [request] = requests_to(&http.sent(), "owner").try_into().expect("one push");
    let notice: Value = serde_json::from_str(&browser.read(request.body())).unwrap();
    assert_eq!(
        notice["url"],
        format!("/workspaces/{}#approval-{}", live.world.workspace.id, approval.id)
    );

    Ok(())
}

#[laravel::test]
async fn a_private_channel_shows_nothing_of_itself_to_an_owner_outside_it(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let mut secret = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    update!(secret {
        visibility: ChannelVisibility::Private
    })
    .await?;
    let (_, talker) = member_of(&world, &secret).await?;
    let browser = browser_of(&world.owner, "owner").await?;
    let mut live = live(&app, world, &secret, &talker).await?;

    live.ask("call-1").await?;

    let [request] = requests_to(&http.sent(), "owner").try_into().expect("one push");
    let text = browser.read(request.body());
    assert!(
        !text.contains(&secret.name),
        "the private name stays out of the push: {text}"
    );
    assert!(text.contains("Channel privado"));

    Ok(())
}

#[laravel::test]
async fn the_reminder_leaves_at_10_minutes_once_and_only_while_pending(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    let browser = browser_of(&owner, "owner").await?;
    let mut live = live(&app, world, &general, &owner).await?;
    let approval = live.ask("call-1").await?;
    assert_eq!(requests_to(&http.sent(), "owner").len(), 1);

    remind_due().await?;
    app.travel(19.minutes());
    remind_due().await?;
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        1,
        "20 minutes are left: too early"
    );

    app.travel(2.minutes());
    remind_due().await?;
    remind_due().await?;
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        2,
        "one reminder, whatever the number of ticks"
    );
    assert!(
        ApprovalRequest::find_or_fail(approval.id).await?.reminded_at.is_some(),
        "the claim is on the row"
    );
    let reminder = requests_to(&http.sent(), "owner").pop().unwrap();
    let notice: Value = serde_json::from_str(&browser.read(reminder.body())).unwrap();
    assert_eq!(notice["tag"], format!("approval-{}", approval.id));
    assert!(
        notice["body"].as_str().unwrap().ends_with("expira em 9 min"),
        "{notice}"
    );

    Ok(())
}

#[laravel::test]
async fn every_request_due_for_a_reminder_becomes_a_job_and_the_tick_sends_nothing(
    app: Application,
) -> laravel::Result<()> {
    let queue = queue::fake().only::<PushApproval>();
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    let mut live = live(&app, world, &general, &owner).await?;
    let first = live.ask("call-1").await?;
    let second = live.ask("call-2").await?;
    queue.assert_pushed_times::<PushApproval>(2);

    app.travel(21.minutes());
    remind_due().await?;

    queue.assert_pushed_times::<PushApproval>(4);
    for approval in [&first, &second] {
        queue.assert_pushed_where::<PushApproval>(|job| job.approval_id == approval.id);
        assert!(ApprovalRequest::find_or_fail(approval.id).await?.reminded_at.is_some());
    }
    assert!(
        http.sent().is_empty(),
        "the tick only claims and queues: {:?}",
        http.sent()
    );

    Ok(())
}

#[laravel::test]
async fn two_requests_due_at_once_both_get_their_reminder(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    let mut live = live(&app, world, &general, &owner).await?;
    live.ask("call-1").await?;
    live.ask("call-2").await?;
    assert_eq!(requests_to(&http.sent(), "owner").len(), 2);

    app.travel(21.minutes());
    remind_due().await?;

    assert_eq!(requests_to(&http.sent(), "owner").len(), 4, "one reminder each");

    Ok(())
}

/// A push service that takes `delay` to answer: plain HTTP on a local port, because the fake cannot wait.
async fn slow_push_service(delay: std::time::Duration) -> u16 {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let port = listener.local_addr().unwrap().port();
    tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                return;
            };
            tokio::spawn(async move {
                use tokio::io::{AsyncReadExt, AsyncWriteExt};
                let mut buffer = [0u8; 8192];
                let _ = socket.read(&mut buffer).await;
                tokio::time::sleep(delay).await;
                let _ = socket
                    .write_all(b"HTTP/1.1 201 Created\r\ncontent-length: 0\r\nconnection: close\r\n\r\n")
                    .await;
            });
        }
    });

    port
}

#[laravel::test]
async fn the_browsers_of_one_push_are_sent_at_the_same_time(_app: Application) -> laravel::Result<()> {
    let port = slow_push_service(std::time::Duration::from_millis(1000)).await;
    let user = User::factory().create().await?;
    for index in 0..4 {
        let browser = Browser::new();
        subscribe(
            &user,
            &format!("http://127.0.0.1:{port}/n{index}"),
            &browser.p256dh,
            &browser.auth,
            "Chrome",
        )
        .await?;
    }
    let outgoing = Outgoing {
        notice: Notice {
            title: "t".to_owned(),
            body: "b".to_owned(),
            tag: "t".to_owned(),
            url: "/".to_owned(),
            urgent: false,
            at: laravel::now().timestamp(),
            actions: Vec::new(),
            decision_url: None,
        },
        ttl: 60,
        topic: None,
    };

    let started = std::time::Instant::now();
    notify_user(user.id, &outgoing).await?;

    assert!(
        started.elapsed() < std::time::Duration::from_millis(2500),
        "four answers of 1 s wait together, not one after the other: {:?}",
        started.elapsed()
    );
    let ok = PushSubscription::query()
        .filter(PushSubscription::last_success_at.is_not_null())
        .count()
        .await?;
    assert_eq!(ok, 4);

    Ok(())
}

#[laravel::test]
async fn a_request_decided_before_the_reminder_gets_no_reminder(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    let mut live = live(&app, world, &general, &owner).await?;
    let approval = live.ask("call-1").await?;

    app.post(format!(
        "/workspaces/{}/approvals/{}/decision",
        live.world.workspace.id, approval.id
    ))
    .acting_as(&owner)
    .json(serde_json::json!({ "decision": "approve_once" }))
    .await
    .assert_status(200);
    app.travel(21.minutes());
    remind_due().await?;

    assert_eq!(
        ApprovalRequest::find_or_fail(approval.id).await?.state,
        ApprovalState::Approved
    );
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        1,
        "only the push of the opening"
    );

    Ok(())
}

#[laravel::test]
async fn a_subscription_the_push_service_calls_gone_leaves_and_a_server_error_does_not(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake()
        .with("push.test/send/gone", 410)
        .with("push.test/send/missing", 404)
        .with("push.test/send/down", 500)
        .with("push.test/send/busy", 429)
        .with("push.test/send/fine", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    for name in ["gone", "missing", "down", "busy", "fine"] {
        browser_of(&owner, name).await?;
    }
    let mut live = live(&app, world, &general, &owner).await?;

    live.ask("call-1").await?;

    let kept: Vec<String> = PushSubscription::query()
        .order_by(PushSubscription::id)
        .get()
        .await?
        .into_iter()
        .map(|subscription| subscription.endpoint)
        .collect();
    assert_eq!(kept, ["down", "busy", "fine"].map(endpoint));
    assert_eq!(requests_to(&http.sent(), "gone").len(), 1);
    let fine = PushSubscription::query()
        .filter(PushSubscription::endpoint.eq(endpoint("fine")))
        .first_or_fail()
        .await?;
    assert!(fine.last_success_at.is_some(), "an accepted push marks the browser");
    let down = PushSubscription::query()
        .filter(PushSubscription::endpoint.eq(endpoint("down")))
        .first_or_fail()
        .await?;
    assert!(down.last_success_at.is_none());

    Ok(())
}

#[laravel::test]
async fn a_push_service_that_is_unreachable_only_leaves_the_subscription_as_it_was(
    app: Application,
) -> laravel::Result<()> {
    let _http = client::fake().with("push.test/*", client::failed_connection());
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    let mut live = live(&app, world, &general, &owner).await?;

    let approval = live.ask("call-1").await?;

    assert_eq!(approval.state, ApprovalState::Pending);
    assert_eq!(PushSubscription::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn access_is_read_at_the_moment_of_sending(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    unlock(&world).await?;
    let general = world.general.clone();
    let (talker_member, talker) = member_of(&world, &general).await?;
    browser_of(&world.owner, "owner").await?;
    browser_of(&talker, "talker").await?;
    let mut live = live(&app, world, &general, &talker).await?;
    let approval = live.ask("call-1").await?;
    assert_eq!(requests_to(&http.sent(), "talker").len(), 1);

    remove_member(&live.world.owner, &talker_member)
        .await
        .expect("the member leaves");
    notify_approval(approval.id).await?;

    assert_eq!(
        requests_to(&http.sent(), "talker").len(),
        1,
        "a removed member gets nothing more"
    );
    assert_eq!(requests_to(&http.sent(), "owner").len(), 2);

    Ok(())
}

#[laravel::test]
async fn the_first_push_makes_one_key_and_the_next_ones_reuse_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    let first = app.get("/push/key").acting_as(&world.owner).await;
    first.assert_status(200);
    let second = app.get("/push/key").acting_as(&world.owner).await;

    assert_eq!(first.json()["key"], second.json()["key"]);
    assert_eq!(VapidSecret::query().count().await?, 1);
    assert!(first.json()["key"].as_str().is_some_and(|key| key.len() == 87));

    Ok(())
}

#[laravel::test]
async fn the_private_key_rests_encrypted_in_the_database(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    app.get("/push/key").acting_as(&world.owner).await.assert_status(200);

    let stored = db::query!("SELECT pkcs8 FROM vapid_secrets")
        .scalar::<String>()
        .await?
        .expect("the key is stored");
    let secret = VapidSecret::query().first_or_fail().await?;
    let plain = STANDARD
        .decode(secret.pkcs8.as_str())
        .expect("the model reads the plain key");

    assert!(VapidKey::from_pkcs8(&plain).is_ok());
    assert_ne!(stored, secret.pkcs8.as_str(), "the column holds a ciphertext");
    assert!(
        STANDARD
            .decode(&stored)
            .ok()
            .and_then(|bytes| VapidKey::from_pkcs8(&bytes).ok())
            .is_none(),
        "the column is not the key in base64"
    );

    Ok(())
}

/// Friday 2026-12-11 in São Paulo (UTC-3); `local` is the clock there.
fn friday_at(local: &str) -> laravel::time::Timestamp {
    format!("2026-12-11T{local}:00-03:00").parse().unwrap()
}

#[laravel::test]
async fn a_manual_do_not_disturb_sends_nothing_not_the_reminder_and_nothing_after_it_ends(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let mut owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    update!(owner {
        dnd_until: laravel::now().timestamp() + 25.minutes()
    })
    .await?;
    let mut live = live(&app, world, &general, &owner).await?;

    let approval = live.ask("call-1").await?;
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        0,
        "the request opens inside the period"
    );

    app.travel(21.minutes());
    remind_due().await?;
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        0,
        "the reminder falls inside the period"
    );

    app.travel(5.minutes());
    remind_due().await?;
    assert_eq!(
        ApprovalRequest::find_or_fail(approval.id).await?.state,
        ApprovalState::Pending
    );
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        0,
        "what fell inside the period is not sent when it ends"
    );

    Ok(())
}

#[laravel::test]
async fn a_recurring_do_not_disturb_that_crosses_midnight_holds_the_request_and_the_reminder(
    app: Application,
) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let mut owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    update!(owner {
        timezone: "America/Sao_Paulo".to_owned(),
        dnd_from: 22 * 60,
        dnd_to: 7 * 60,
        dnd_days: 0b001_0000,
    })
    .await?;
    app.travel_to(friday_at("23:50"));
    let mut live = live(&app, world, &general, &owner).await?;

    live.ask("call-1").await?;
    assert_eq!(requests_to(&http.sent(), "owner").len(), 0, "Friday 23:50");

    app.travel(21.minutes());
    remind_due().await?;
    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        0,
        "the reminder at Saturday 00:11 still belongs to Friday night"
    );

    Ok(())
}

#[laravel::test]
async fn outside_the_recurring_period_the_push_goes_out(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let mut owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    update!(owner {
        timezone: "America/Sao_Paulo".to_owned(),
        dnd_from: 22 * 60,
        dnd_to: 7 * 60,
        dnd_days: 0b001_0000,
    })
    .await?;
    app.travel_to(friday_at("21:00"));
    let mut live = live(&app, world, &general, &owner).await?;

    live.ask("call-1").await?;

    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        1,
        "Friday 21:00 is before the period"
    );

    Ok(())
}

#[laravel::test]
async fn the_user_without_a_zone_of_their_own_follows_the_first_workspace(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let mut workspace = world.workspace.clone();
    update!(workspace {
        timezone: "America/Sao_Paulo".to_owned()
    })
    .await?;
    let mut owner = world.owner.clone();
    browser_of(&owner, "owner").await?;
    update!(owner {
        dnd_from: 22 * 60,
        dnd_to: 7 * 60,
        dnd_days: 0b001_0000,
    })
    .await?;
    app.travel_to(friday_at("23:50"));
    let mut live = live(&app, world, &general, &owner).await?;

    live.ask("call-1").await?;

    assert_eq!(
        requests_to(&http.sent(), "owner").len(),
        0,
        "23:50 in São Paulo is 02:50 UTC of Saturday: UTC alone would let it through"
    );

    Ok(())
}

#[laravel::test]
async fn hiding_the_preview_leaves_only_who_asked_and_how_long_it_waits(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let mut owner = world.owner.clone();
    let browser = browser_of(&owner, "owner").await?;
    update!(owner { hide_preview: true }).await?;
    let mut live = live(&app, world, &general, &owner).await?;

    live.ask("call-1").await?;

    let [request] = requests_to(&http.sent(), "owner").try_into().expect("one push");
    let text = browser.read(request.body());
    let notice: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(notice["title"], "Pedido de aprovação de @revisor");
    assert_eq!(notice["body"], "Expira em 30 min");
    for secret in ["git push", "Orquestra", live.world.general.name.as_str()] {
        assert!(!text.contains(secret), "{secret} leaves with the preview: {text}");
    }
    assert!(
        notice["url"].as_str().unwrap().contains("#approval-"),
        "the click still opens the card"
    );

    Ok(())
}

/// The approval push of the owner in `general`, read by the browser, and the request it asks about.
async fn approval_notice(app: &Application) -> laravel::Result<(Value, ApprovalRequest, World)> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let owner = world.owner.clone();
    let browser = browser_of(&owner, "owner").await?;
    let mut live = live(app, world, &general, &owner).await?;

    let approval = live.ask("call-1").await?;

    let [request] = requests_to(&http.sent(), "owner").try_into().expect("one push");
    let notice = serde_json::from_str(&browser.read(request.body())).unwrap();

    Ok((notice, approval, live.world))
}

#[laravel::test]
async fn the_approval_push_offers_approve_and_reject_with_the_decision_url(app: Application) -> laravel::Result<()> {
    let (notice, approval, world) = approval_notice(&app).await?;

    assert_eq!(
        notice["actions"],
        serde_json::json!([
            { "action": "approve", "title": "Aprovar" },
            { "action": "reject", "title": "Rejeitar" },
        ])
    );
    assert_eq!(
        notice["decision_url"],
        format!("/workspaces/{}/approvals/{}/decision", world.workspace.id, approval.id)
    );

    Ok(())
}

/// The approval push of the owner for `action`, read by the browser; `hide_preview` is the setting of the owner.
async fn notice_of(app: &Application, action: ApprovalAction, hide_preview: bool) -> laravel::Result<Value> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    let general = world.general.clone();
    let mut owner = world.owner.clone();
    let browser = browser_of(&owner, "owner").await?;
    update!(owner { hide_preview }).await?;
    let mut live = live(app, world, &general, &owner).await?;

    live.ask_to("call-1", action).await?;

    let [request] = requests_to(&http.sent(), "owner").try_into().expect("one push");

    Ok(serde_json::from_str(&browser.read(request.body())).unwrap())
}

fn command(text: &str) -> ApprovalAction {
    ApprovalAction::Command {
        command: text.to_owned(),
    }
}

#[laravel::test]
async fn the_buttons_only_come_when_the_text_shows_the_whole_action(app: Application) -> laravel::Result<()> {
    let hidden = notice_of(&app, command("git push"), true).await?;
    let two_lines = notice_of(&app, command("git status\nrm -rf /"), false).await?;
    let cut = notice_of(&app, command(&"a".repeat(100)), false).await?;
    let edit = notice_of(
        &app,
        ApprovalAction::Edit {
            path: "src/app.rs".to_owned(),
            diff: None,
            input: None,
        },
        false,
    )
    .await?;
    let fits = notice_of(&app, command(&"a".repeat(94)), false).await?;

    for notice in [&hidden, &two_lines, &cut, &edit] {
        assert!(notice.get("actions").is_none(), "no buttons: {notice}");
        assert!(notice.get("decision_url").is_none(), "no decision url: {notice}");
    }
    assert!(fits["actions"].is_array(), "one line, not cut: {fits}");
    assert!(fits["decision_url"].is_string());

    Ok(())
}

#[laravel::test(app = app::testing::without_push_actions)]
async fn with_the_actions_flag_off_the_approval_push_has_no_actions_and_no_decision_url(
    app: Application,
) -> laravel::Result<()> {
    let (notice, _, _) = approval_notice(&app).await?;

    assert!(notice.get("actions").is_none());
    assert!(notice.get("decision_url").is_none());
    assert_eq!(notice["urgent"], true);

    Ok(())
}

/// What `public/sw.js` sends: the page of the same origin, JSON, the session cookie, no form token.
fn as_the_service_worker(request: laravel::testing::TestRequest) -> laravel::testing::TestRequest {
    request
        .header("sec-fetch-site", "same-origin")
        .header("accept", "application/json")
}

#[laravel::test]
async fn the_decision_url_of_the_push_takes_the_decision_as_the_service_worker_sends_it(
    app: Application,
) -> laravel::Result<()> {
    let (notice, approval, world) = approval_notice(&app).await?;
    let url = notice["decision_url"].as_str().unwrap().to_owned();

    as_the_service_worker(app.post(&url).acting_as(&world.owner))
        .json(serde_json::json!({ "decision": "approve_once" }))
        .await
        .assert_ok();

    let decided = ApprovalRequest::find_or_fail(approval.id).await?;
    assert_eq!(decided.state, app::models::ApprovalState::Approved);

    Ok(())
}

#[laravel::test]
async fn the_decision_url_refuses_a_request_without_a_session_and_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let (notice, approval, _) = approval_notice(&app).await?;
    let url = notice["decision_url"].as_str().unwrap().to_owned();

    as_the_service_worker(app.post(&url))
        .json(serde_json::json!({ "decision": "approve_once" }))
        .await
        .assert_unauthorized();

    let still = ApprovalRequest::find_or_fail(approval.id).await?;
    assert_eq!(still.state, app::models::ApprovalState::Pending);

    Ok(())
}

#[laravel::test]
async fn the_origin_who_gets_the_actions_decides_through_the_same_url(app: Application) -> laravel::Result<()> {
    let http = client::fake().with("push.test/*", 201);
    let world = world().await?;
    unlock(&world).await?;
    let general = world.general.clone();
    let (_, talker) = member_of(&world, &general).await?;
    let browser = browser_of(&talker, "talker").await?;
    let mut live = live(&app, world, &general, &talker).await?;

    let approval = live.ask("call-1").await?;

    let [request] = requests_to(&http.sent(), "talker").try_into().expect("one push");
    let notice: Value = serde_json::from_str(&browser.read(request.body())).unwrap();
    assert!(notice["actions"].is_array());
    as_the_service_worker(app.post(notice["decision_url"].as_str().unwrap()).acting_as(&talker))
        .json(serde_json::json!({ "decision": "reject" }))
        .await
        .assert_ok();
    let decided = ApprovalRequest::find_or_fail(approval.id).await?;
    assert_eq!(decided.state, app::models::ApprovalState::Rejected);

    Ok(())
}

#[laravel::test]
async fn a_cross_site_post_without_the_token_does_not_decide(app: Application) -> laravel::Result<()> {
    let (notice, approval, world) = approval_notice(&app).await?;

    app.post(notice["decision_url"].as_str().unwrap())
        .acting_as(&world.owner)
        .header("sec-fetch-site", "cross-site")
        .json(serde_json::json!({ "decision": "approve_once" }))
        .await
        .assert_status(419);

    let still = ApprovalRequest::find_or_fail(approval.id).await?;
    assert_eq!(still.state, app::models::ApprovalState::Pending);

    Ok(())
}
