use app::actions::channels::join_channel;
use app::actions::messages::{PublishTarget, publish_message};
use app::actions::workspaces::create_workspace;
use app::models::{Channel, Member, Message, User, Workspace};
use app::services::workspace_stream::{StreamConnection, StreamEnvelope, WorkspaceStream};
use std::io::{Read, Write, copy};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Instant;

use laravel::db;
use laravel::task;
use laravel::testing::prelude::*;

struct Setup {
    user: User,
    member: Member,
    workspace: Workspace,
    general: Channel,
}

async fn setup() -> laravel::Result<Setup> {
    let user = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &user, "Orquestra").await).await?;
    let member = Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    let general = Channel::find_or_fail(
        workspace
            .default_channel_id
            .expect("every workspace has a default channel"),
    )
    .await?;

    Ok(Setup {
        user,
        member,
        workspace,
        general,
    })
}

/// A `Private` `Channel` of the `Workspace` with one new participant, who isn't the `Setup`'s `User`.
async fn private_channel_of_another_member(workspace: &Workspace) -> laravel::Result<(Member, Channel)> {
    let member = Member::factory().for_(Member::workspace, workspace).create().await?;
    let channel = Channel::factory()
        .private()
        .for_(Channel::workspace, workspace)
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &channel).await).await?;

    Ok((member, channel))
}

async fn next(connection: &mut StreamConnection) -> Option<StreamEnvelope> {
    task::timeout(2.seconds(), connection.receiver.recv())
        .await
        .expect("the stream should deliver within 2 s")
}

fn envelope(workspace_id: i64, kind: &str, user_ids: Vec<i64>) -> StreamEnvelope {
    StreamEnvelope {
        workspace_id,
        kind: kind.to_owned(),
        data: json!({}),
        user_ids,
        open_channel_id: None,
    }
}

#[laravel::test]
async fn a_member_receives_message_created_from_their_channels_but_not_from_a_private_one_they_are_not_in(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
    } = setup().await?;
    let (other, private) = private_channel_of_another_member(&workspace).await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(workspace.id, user.id, vec![]);

    publish_message(
        &other,
        PublishTarget::Conversation(&private),
        "segredo",
        laravel::str::uuid(),
    )
    .await?;
    publish_message(
        &member,
        PublishTarget::Conversation(&general),
        "Olá, orquestra",
        laravel::str::uuid(),
    )
    .await?;

    // Both go through the same Redis channel in order, so the private one would arrive first.
    let received = next(&mut connection).await.expect("a message.created envelope");
    let message = Message::query()
        .filter(Message::channel_id.eq(general.id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (received.workspace_id, received.kind.as_str()),
        (workspace.id, "message.created")
    );
    assert_eq!(received.data["id"], json!(message.id));
    assert_eq!(received.data["body"], json!("Olá, orquestra"));

    Ok(())
}

#[laravel::test]
async fn a_second_application_in_the_same_file_also_receives_events(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(workspace.id, user.id, vec![]);

    app.post(format!("/workspaces/{}/channels/{}/messages", workspace.id, general.id))
        .acting_as(&user)
        .json(json!({ "body": "Segundo teste", "client_id": laravel::str::uuid() }))
        .await
        .assert_status(201);

    let received = next(&mut connection).await.expect("a message.created envelope");
    assert_eq!(received.kind, "message.created");
    assert_eq!(received.data["body"], json!("Segundo teste"));

    Ok(())
}

#[laravel::test]
async fn membership_changed_arrives_and_then_the_connection_ends(app: Application) -> laravel::Result<()> {
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(1, 7, vec![]);

    stream.deliver(&envelope(1, "membership.changed", vec![7]));

    assert_eq!(
        next(&mut connection).await.map(|envelope| envelope.kind).as_deref(),
        Some("membership.changed")
    );
    assert!(next(&mut connection).await.is_none());

    Ok(())
}

#[laravel::test]
async fn a_connection_with_a_full_buffer_is_removed(app: Application) -> laravel::Result<()> {
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(1, 7, vec![]);

    for _ in 0..257 {
        stream.deliver(&envelope(1, "message.created", vec![7]));
    }

    let mut received = 0;
    while next(&mut connection).await.is_some() {
        received += 1;
    }
    assert_eq!(received, 256);

    Ok(())
}

#[laravel::test]
async fn opening_the_stream_without_an_active_member_responds_404(app: Application) -> laravel::Result<()> {
    let Setup { workspace, .. } = setup().await?;
    let stranger = User::factory().create().await?;

    app.get(format!("/workspaces/{}/stream", workspace.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_stream_sends_events_and_ends_after_membership_changed(app: Application) -> laravel::Result<()> {
    let Setup { user, workspace, .. } = setup().await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let (workspace_id, user_id) = (workspace.id, user.id);
    task::spawn(async move {
        task::sleep(100.milliseconds()).await;
        stream.deliver(&envelope(workspace_id, "membership.changed", vec![user_id]));
    });

    app.get(format!("/workspaces/{}/stream", workspace.id))
        .acting_as(&user)
        .await
        .assert_ok()
        .assert_header_contains("content-type", "text/event-stream")
        .assert_see("event: membership.changed");

    Ok(())
}

#[laravel::test]
async fn the_hub_drops_the_stream_of_a_client_that_left_without_waiting_for_an_event(
    app: Application,
) -> laravel::Result<()> {
    let Setup { user, workspace, .. } = setup().await?;
    let stream = app.resolve::<WorkspaceStream>().await;

    // The client leaves while the stream is still open.
    let _ = task::timeout(
        500.milliseconds(),
        app.get(format!("/workspaces/{}/stream", workspace.id)).acting_as(&user),
    )
    .await;
    assert_eq!(stream.open_connections(), 1);

    task::timeout(20.seconds(), async {
        while stream.open_connections() > 0 {
            task::sleep(100.milliseconds()).await;
        }
    })
    .await
    .expect("the hub should drop the stream within 20 s of the client leaving");

    Ok(())
}

#[laravel::test]
async fn the_membership_probe_tells_whether_the_channel_is_visible(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        member,
        workspace,
        general,
    } = setup().await?;
    let (_, hidden) = private_channel_of_another_member(&workspace).await?;
    let joined = Channel::factory()
        .private()
        .for_(Channel::workspace, &workspace)
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &joined).await).await?;
    let probe = |channel: Option<i64>| {
        let query = channel.map(|id| format!("?channel={id}")).unwrap_or_default();
        app.get(format!("/workspaces/{}/membership{query}", workspace.id))
            .acting_as(&user)
            .header("Accept", "application/json")
    };

    for (channel, visible) in [
        (Some(general.id), true),
        (Some(joined.id), true),
        (Some(hidden.id), false),
        (None, true),
    ] {
        probe(channel)
            .await
            .assert_ok()
            .assert_json_path("channel_visible", visible);
    }

    let stranger = User::factory().create().await?;
    app.get(format!(
        "/workspaces/{}/membership?channel={}",
        workspace.id, general.id
    ))
    .acting_as(&stranger)
    .header("Accept", "application/json")
    .await
    .assert_not_found();

    Ok(())
}

fn delta(workspace_id: i64, user_ids: Vec<i64>, channel_id: i64) -> StreamEnvelope {
    StreamEnvelope {
        open_channel_id: Some(channel_id),
        ..envelope(workspace_id, "run.delta", user_ids)
    }
}

#[laravel::test]
async fn an_envelope_with_an_open_channel_reaches_only_the_connections_with_that_channel_open(
    app: Application,
) -> laravel::Result<()> {
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut same = stream.connect(1, 7, vec![10]);
    let mut other_channel = stream.connect(1, 7, vec![11]);
    let mut none_open = stream.connect(1, 7, vec![]);
    let mut other_user = stream.connect(1, 8, vec![10]);

    stream.deliver(&delta(1, vec![7], 10));
    stream.deliver(&envelope(1, "run.updated", vec![7]));

    assert_eq!(next(&mut same).await.expect("the delta").kind, "run.delta");
    assert_eq!(next(&mut same).await.expect("the update").kind, "run.updated");
    for connection in [&mut other_channel, &mut none_open] {
        assert_eq!(next(connection).await.expect("only the update").kind, "run.updated");
        assert!(connection.receiver.try_recv().is_err());
    }
    assert!(other_user.receiver.try_recv().is_err());

    Ok(())
}

#[laravel::test]
async fn dropping_the_recipients_closes_only_the_connections_that_would_receive_the_envelope(
    app: Application,
) -> laravel::Result<()> {
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut receives = stream.connect(1, 7, vec![10]);
    let _other_channel = stream.connect(1, 7, vec![11]);
    let _other_user = stream.connect(1, 8, vec![10]);
    assert_eq!(stream.open_connections(), 3);

    stream.drop_recipients(&delta(1, vec![7], 10));

    assert_eq!(stream.open_connections(), 2);
    assert!(next(&mut receives).await.is_none());

    Ok(())
}

#[laravel::test]
async fn the_stream_uses_the_channel_of_the_query_only_when_the_member_participates(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    let (_, private) = private_channel_of_another_member(&workspace).await?;
    let stream = app.resolve::<WorkspaceStream>().await;

    for (channel, receives) in [(general.id, true), (private.id, false)] {
        let (stream, user_id, workspace_id) = (stream.clone(), user.id, workspace.id);
        task::spawn(async move {
            task::sleep(200.milliseconds()).await;
            stream.deliver(&delta(workspace_id, vec![user_id], channel));
            stream.deliver(&envelope(workspace_id, "membership.changed", vec![user_id]));
        });

        let response = app
            .get(format!("/workspaces/{}/stream?channel={channel}", workspace.id))
            .acting_as(&user)
            .await;
        let response = response.assert_ok();
        if receives {
            response.assert_see("event: run.delta");
        } else {
            response.assert_dont_see("event: run.delta");
        }
    }

    Ok(())
}

fn redis_down() -> Application {
    app::testing::configure()
        .with_envs([("REDIS_URL", "redis://127.0.0.1:1")])
        .create()
}

#[laravel::test(app = redis_down)]
async fn publishing_still_stores_the_message_when_redis_is_down(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;

    app.post(format!("/workspaces/{}/channels/{}/messages", workspace.id, general.id))
        .acting_as(&user)
        .json(json!({ "body": "Sem Redis", "client_id": laravel::str::uuid() }))
        .await
        .assert_status(201);

    app.assert_database_has("messages", json!({ "channel_id": general.id, "body": "Sem Redis" }))
        .await;

    Ok(())
}

/// Accepts connections and never answers, like a Redis host that stopped responding.
fn redis_unresponsive() -> Application {
    let silent = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let url = format!("redis://{}", silent.local_addr().expect("a bound address"));
    std::mem::forget(silent);

    app::testing::configure().with_envs([("REDIS_URL", url)]).create()
}

#[laravel::test(app = redis_unresponsive)]
async fn publishing_responds_quickly_when_redis_does_not_answer(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    // Startup waits for the subscription's connect timeout once; this test is about each POST.
    app.resolve::<WorkspaceStream>().await;

    let started = Instant::now();
    app.post(format!("/workspaces/{}/channels/{}/messages", workspace.id, general.id))
        .acting_as(&user)
        .json(json!({ "body": "Redis mudo", "client_id": laravel::str::uuid() }))
        .await
        .assert_status(201);

    let elapsed = started.elapsed();
    assert!(elapsed.as_millis() < 1500, "the POST took {elapsed:?}");

    Ok(())
}

static REDIS_COMING_BACK: OnceLock<u16> = OnceLock::new();

/// Redis behind a port that refuses until the test forwards it to the real Redis.
fn redis_coming_back() -> Application {
    let free = TcpListener::bind("127.0.0.1:0").expect("a free port");
    let port = free.local_addr().expect("a bound address").port();
    drop(free);
    REDIS_COMING_BACK.set(port).expect("one test uses this application");

    app::testing::configure()
        .with_envs([("REDIS_URL", format!("redis://127.0.0.1:{port}"))])
        .create()
}

fn forward_to_redis(listener: TcpListener) {
    std::thread::spawn(move || {
        for client in listener.incoming().flatten() {
            let redis = TcpStream::connect("127.0.0.1:6379").expect("the local Redis");
            let (mut to_redis, mut from_redis) = (redis.try_clone().expect("a Redis handle"), redis);
            let (mut from_client, mut to_client) = (client.try_clone().expect("a client handle"), client);
            std::thread::spawn(move || copy(&mut from_client, &mut to_redis));
            std::thread::spawn(move || copy(&mut from_redis, &mut to_client));
        }
    });
}

#[laravel::test(app = redis_coming_back)]
async fn streams_close_when_the_subscription_comes_back_so_tabs_reload_what_they_missed(
    app: Application,
) -> laravel::Result<()> {
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(1, 7, vec![]);

    let port = *REDIS_COMING_BACK.get().expect("the application picked a port");
    forward_to_redis(TcpListener::bind(("127.0.0.1", port)).expect("the port is still free"));

    let ended = task::timeout(5.seconds(), connection.receiver.recv())
        .await
        .expect("the stream should close within 5 s of Redis coming back");
    assert!(ended.is_none());

    Ok(())
}

/// A proxy to the local Redis that can silence or cut the connections it forwards, in the order they opened.
#[derive(Clone, Default)]
struct RedisProxy {
    links: Arc<Mutex<Vec<Link>>>,
    refusing: Arc<AtomicBool>,
}

struct Link {
    client: TcpStream,
    redis: TcpStream,
    silenced: Arc<AtomicBool>,
}

impl RedisProxy {
    fn application(slot: &'static OnceLock<RedisProxy>) -> Application {
        let listener = TcpListener::bind("127.0.0.1:0").expect("a free port");
        let url = format!("redis://{}", listener.local_addr().expect("a bound address"));
        let proxy = Self::default();
        assert!(slot.set(proxy.clone()).is_ok(), "one test uses this application");
        std::thread::spawn(move || {
            for client in listener.incoming().flatten() {
                if proxy.refusing.load(SeqCst) {
                    continue;
                }
                let redis = TcpStream::connect("127.0.0.1:6379").expect("the local Redis");
                let silenced = Arc::new(AtomicBool::default());
                pump(&client, &redis, &silenced);
                pump(&redis, &client, &silenced);
                proxy.links.lock().unwrap().push(Link {
                    client,
                    redis,
                    silenced,
                });
            }
        });

        app::testing::configure().with_envs([("REDIS_URL", url)]).create()
    }

    /// Every open connection stops answering without closing, like a Redis host lost behind a NAT.
    fn silence(&self) {
        for link in self.links.lock().unwrap().iter() {
            link.silenced.store(true, SeqCst);
        }
    }

    /// Closes the first connection, which is the subscription's, and refuses new ones.
    fn cut_subscription(&self) {
        self.refusing.store(true, SeqCst);
        let links = self.links.lock().unwrap();
        for socket in [&links[0].client, &links[0].redis] {
            let _ = socket.shutdown(Shutdown::Both);
        }
    }
}

fn pump(from: &TcpStream, to: &TcpStream, silenced: &Arc<AtomicBool>) {
    let (mut from, mut to) = (from.try_clone().expect("a handle"), to.try_clone().expect("a handle"));
    let silenced = silenced.clone();
    std::thread::spawn(move || {
        let mut buffer = [0; 4096];
        while let Ok(read @ 1..) = from.read(&mut buffer) {
            if !silenced.load(SeqCst) && to.write_all(&buffer[..read]).is_err() {
                break;
            }
        }
        let _ = to.shutdown(Shutdown::Both);
    });
}

/// Subscribes on the local Redis, past the proxy, and tells whether a message with `text` was published.
fn watch_for(channel: &str, text: &'static str) -> Arc<AtomicBool> {
    let mut redis = TcpStream::connect("127.0.0.1:6379").expect("the local Redis");
    write!(redis, "*2\r\n$9\r\nSUBSCRIBE\r\n${}\r\n{channel}\r\n", channel.len()).expect("a SUBSCRIBE");
    let seen = Arc::new(AtomicBool::default());
    let flag = seen.clone();
    std::thread::spawn(move || {
        let (mut received, mut buffer) = (Vec::new(), [0; 4096]);
        while let Ok(read @ 1..) = redis.read(&mut buffer) {
            received.extend_from_slice(&buffer[..read]);
            if received.windows(text.len()).any(|window| window == text.as_bytes()) {
                flag.store(true, SeqCst);
            }
        }
    });

    seen
}

static SILENCED: OnceLock<RedisProxy> = OnceLock::new();

fn redis_silenced_later() -> Application {
    RedisProxy::application(&SILENCED)
}

#[laravel::test(app = redis_silenced_later)]
async fn publishing_recovers_when_the_redis_connection_stops_answering(app: Application) -> laravel::Result<()> {
    let Setup {
        user,
        workspace,
        general,
        ..
    } = setup().await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let post = |body: &str| {
        app.post(format!("/workspaces/{}/channels/{}/messages", workspace.id, general.id))
            .acting_as(&user)
            .json(json!({ "body": body, "client_id": laravel::str::uuid() }))
    };
    post("Antes do silencio").await.assert_status(201);

    SILENCED.get().expect("the application started the proxy").silence();
    let seen = watch_for(stream.channel_name(), "Depois do silencio");

    let recovered = task::timeout(12.seconds(), async {
        while !seen.load(SeqCst) {
            post("Depois do silencio").await.assert_status(201);
            task::sleep(500.milliseconds()).await;
        }
    })
    .await;
    assert!(recovered.is_ok(), "publishing should reach Redis again within 12 s");

    Ok(())
}

static CUT: OnceLock<RedisProxy> = OnceLock::new();

fn redis_subscription_cut_later() -> Application {
    RedisProxy::application(&CUT)
}

#[laravel::test(app = redis_subscription_cut_later)]
async fn a_publish_no_subscriber_receives_closes_the_recipients_streams(app: Application) -> laravel::Result<()> {
    let stream = app.resolve::<WorkspaceStream>().await;
    stream.publish(&envelope(1, "message.created", vec![9])).await?;
    let mut recipient = stream.connect(1, 7, vec![]);
    let _other = stream.connect(1, 8, vec![]);

    CUT.get().expect("the application started the proxy").cut_subscription();

    let closed = task::timeout(3.seconds(), async {
        loop {
            let _ = stream.publish(&envelope(1, "message.created", vec![7])).await;
            if let Ok(None) = task::timeout(100.milliseconds(), recipient.receiver.recv()).await {
                break;
            }
        }
    })
    .await;
    assert!(closed.is_ok(), "the recipient's stream should close within 3 s");
    assert_eq!(stream.open_connections(), 1);

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn stream_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    app.get("/workspaces/1/stream").await.assert_not_found();
    app.get("/workspaces/1/membership").await.assert_not_found();
}
