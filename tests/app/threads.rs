use crate::support;

use app::actions::channel_agents::remove_agent;
use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::members::remove_member;
use app::actions::read_markers::unread_count;
use app::events::{ApprovalUpdated, ThreadUpdated};
use app::http::current_member::CurrentMember;
use app::models::{
    Agent, AgentSession, ApprovalContext, ApprovalKind, ApprovalPayload, ApprovalRequest, ApprovalState, Channel,
    ChannelVisibility, ConversationKind, DeviceGrant, DirectInfo, Member, MemberRole, Message, ReadMarker, Run,
    RunStatus, RunTrigger, User, conversation_label, queue_label,
};
use app::services::workspace_stream::{StreamConnection, WorkspaceStream};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::{event, task};
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, RunEvent};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

/// An active `Member` of the world's `Workspace`, in `general`.
async fn person(world: &World, name: &'static str) -> laravel::Result<(User, Member)> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    Ok((user, member))
}

/// The id of the `Message` that `owner` publishes in `channel`.
async fn root_message(world: &World, app: &Application, channel: &Channel, body: &str) -> laravel::Result<Message> {
    let response = world.say(app, channel, body).await;
    response.assert_status(201);

    Message::find_or_fail(response.json()["message"]["id"].as_i64().expect("a message id")).await
}

fn replies_url(world: &World, root: &Channel, parent: &Message) -> String {
    format!("{}/messages/{}/replies", world.channel_url(root), parent.id)
}

async fn reply_as(
    world: &World,
    app: &Application,
    user: &User,
    parent: &Message,
    body: &str,
    client_id: laravel::str::Uuid,
) -> TestResponse {
    let root = Channel::find_or_fail(parent.channel_id).await.expect("the root");
    app.post(replies_url(world, &root, parent))
        .acting_as(user)
        .json(json!({ "body": body, "client_id": client_id }))
        .await
}

async fn reply(world: &World, app: &Application, parent: &Message, body: &str) -> TestResponse {
    reply_as(world, app, &world.owner, parent, body, laravel::str::uuid()).await
}

async fn thread_of(parent: &Message) -> laravel::Result<Channel> {
    Channel::query()
        .filter(Channel::parent_message_id.eq(parent.id))
        .first_or_fail()
        .await
}

async fn threads() -> laravel::Result<u64> {
    Channel::query()
        .filter(Channel::kind.eq(ConversationKind::Thread))
        .count()
        .await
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
async fn the_first_reply_creates_the_thread_and_the_next_one_reuses_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;

    let first = reply(&world, &app, &parent, "Primeira").await;
    first.assert_status(201);
    reply(&world, &app, &parent, "Segunda").await.assert_status(201);

    let thread = thread_of(&parent).await?;
    assert_eq!(threads().await?, 1);
    assert_eq!(thread.kind, ConversationKind::Thread);
    assert_eq!(thread.visibility, ChannelVisibility::Private);
    assert_eq!(thread.name, format!("thread:{}", parent.id));
    assert_eq!(thread.root_channel_id, Some(world.general.id));
    assert_eq!(thread.parent_message_id, Some(parent.id));
    assert_eq!(thread.workspace_id, world.workspace.id);
    assert_eq!(thread.last_sequence, 2);
    let replies = Message::query()
        .filter(Message::channel_id.eq(thread.id))
        .order_by(Message::sequence)
        .get()
        .await?;
    assert_eq!(
        replies.iter().map(|reply| reply.body.as_str()).collect::<Vec<_>>(),
        ["Primeira", "Segunda"]
    );
    let payload = &first.json()["message"];
    assert_eq!(payload["channel_id"], json!(thread.id));
    assert_eq!(payload["conversation"]["kind"], json!("thread"));
    assert_eq!(payload["conversation"]["id"], json!(thread.id));
    assert_eq!(payload["conversation"]["root_id"], json!(world.general.id));
    assert_eq!(payload["conversation"]["thread_parent_message_id"], json!(parent.id));

    Ok(())
}

#[laravel::test]
async fn resending_a_reply_with_the_same_client_id_returns_it_without_a_second_message(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let client_id = laravel::str::uuid();

    let first = reply_as(&world, &app, &world.owner, &parent, "Oi", client_id).await;
    first.assert_status(201);
    let again = reply_as(&world, &app, &world.owner, &parent, "Oi", client_id).await;
    again.assert_status(200);
    reply_as(&world, &app, &world.owner, &parent, "Outro texto", client_id)
        .await
        .assert_status(409);

    assert_eq!(again.json()["message"]["id"], first.json()["message"]["id"]);
    assert_eq!(Message::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_first_reply_whose_client_id_belongs_to_another_conversation_is_refused_without_a_thread(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let elsewhere = world.channel().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let used = laravel::str::uuid();
    world
        .say_as(&app, &world.owner, &elsewhere, "Já usado", used)
        .await
        .assert_status(201);

    reply_as(&world, &app, &world.owner, &parent, "Já usado", used)
        .await
        .assert_status(409)
        .assert_json(json!({ "error": "client_id já usado com outro conteúdo" }));

    assert_eq!(threads().await?, 0);
    assert_eq!(Message::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_reply_refuses_a_thread_a_foreign_parent_and_a_stranger(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let elsewhere = world.channel().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let foreign = root_message(&world, &app, &elsewhere, "Em outro canal").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    let inside_thread = Message::query()
        .filter(Message::channel_id.eq(thread.id))
        .first_or_fail()
        .await?;

    app.post(replies_url(&world, &thread, &inside_thread))
        .acting_as(&world.owner)
        .json(json!({ "body": "Dentro", "client_id": laravel::str::uuid() }))
        .await
        .assert_status(422)
        .assert_json(json!({ "error": "Não há Thread dentro de Thread." }));
    app.post(replies_url(&world, &world.general, &foreign))
        .acting_as(&world.owner)
        .json(json!({ "body": "Cruzada", "client_id": laravel::str::uuid() }))
        .await
        .assert_not_found();
    reply_as(&world, &app, &outside, &parent, "Intruso", laravel::str::uuid())
        .await
        .assert_not_found();

    assert_eq!(threads().await?, 1);
    assert_eq!(Message::query().count().await?, 3);

    Ok(())
}

#[laravel::test]
async fn a_thread_has_no_page_or_direct_post_but_serves_history_and_read_markers_to_a_participant(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let first = reply(&world, &app, &parent, "Primeira").await;
    let first_id = first.json()["message"]["id"].clone();
    let thread = thread_of(&parent).await?;
    let url = world.channel_url(&thread);

    app.get(&url).acting_as(&world.owner).await.assert_not_found();
    app.post(format!("{url}/messages"))
        .acting_as(&world.owner)
        .json(json!({ "body": "Direto", "client_id": laravel::str::uuid() }))
        .await
        .assert_not_found();
    app.get(format!("{url}/messages"))
        .acting_as(&world.owner)
        .await
        .assert_status(200)
        .assert_json_path("messages.0.body", json!("Primeira"));
    app.put(format!("{url}/read-marker"))
        .acting_as(&world.owner)
        .json(json!({ "message_id": first_id }))
        .await
        .assert_status(200);
    app.post(format!("{url}/unread"))
        .acting_as(&world.owner)
        .json(json!({ "message_id": first_id }))
        .await
        .assert_status(200);
    app.get(format!("{url}/messages")).acting_as(&outside).await.assert_ok();
    app.put(format!("{url}/read-marker"))
        .acting_as(&outside)
        .json(json!({ "message_id": first_id }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn replying_in_a_direct_message_whose_other_member_was_removed_is_refused(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia.clone())).await?;
    let parent = root_message(&world, &app, &direct, "Oi, Bia").await?;
    reply_as(&world, &app, &bia_user, &parent, "Oi, Ana", laravel::str::uuid())
        .await
        .assert_status(201);
    remove_member(&world.owner, &bia).await.expect("the member is removed");

    reply(&world, &app, &parent, "Ainda aí?")
        .await
        .assert_status(409)
        .assert_json(json!({ "error": "Bia não faz mais parte do Workspace" }));

    assert_eq!(Message::query().count().await?, 2);

    Ok(())
}

#[laravel::test]
async fn a_reply_leaves_the_root_sequence_and_unread_counts_alone(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;

    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    reply(&world, &app, &parent, "Segunda").await.assert_status(201);

    assert_eq!(Channel::find_or_fail(world.general.id).await?.last_sequence, 1);
    assert_eq!(unread_count(bia.id, world.general.id).await?, 1);
    let thread = thread_of(&parent).await?;
    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("shell.channels.0.unread_count", 1)
        .has_count("conversation.messages", 1);
    assert_eq!(
        ReadMarker::query()
            .filter(ReadMarker::member_id.eq(world.member.id) & ReadMarker::channel_id.eq(thread.id))
            .count()
            .await?,
        1
    );

    Ok(())
}

#[laravel::test]
async fn a_reply_reaches_every_root_participant_as_message_created_and_thread_updated(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let (_, outside_user) = world.other_members().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut ana = stream.connect(world.workspace.id, world.owner.id, vec![]);
    let mut bia_tab = stream.connect(world.workspace.id, bia_user.id, vec![]);
    let mut stranger = stream.connect(world.workspace.id, outside_user.id, vec![]);

    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    reply_as(&world, &app, &bia_user, &parent, "Segunda", laravel::str::uuid())
        .await
        .assert_status(201);
    reply(&world, &app, &parent, "Terceira").await.assert_status(201);

    let thread = thread_of(&parent).await?;
    let received = drain(&mut bia_tab).await;
    let updates: Vec<_> = received
        .iter()
        .filter(|(kind, _)| kind == "thread.updated")
        .map(|(_, data)| data)
        .collect();
    let created: Vec<_> = received
        .iter()
        .filter(|(kind, data)| kind == "message.created" && data["channel_id"] == json!(thread.id))
        .collect();
    assert_eq!(updates.len(), 3);
    assert_eq!(created.len(), 3);
    let last = updates[2];
    assert_eq!(last["id"], json!(thread.id));
    assert_eq!(last["parent_message_id"], json!(parent.id));
    assert_eq!(last["reply_count"], json!(3));
    assert_eq!(last["unread_count"], json!(null));
    assert_eq!(
        last["authors"],
        json!([
            { "type": "member", "member_id": world.member.id, "name": "Ana" },
            { "type": "member", "member_id": bia.id, "name": "Bia" },
        ])
    );
    assert!(last["last_reply_at"].is_string());
    let ana_received = drain(&mut ana).await;
    assert!(ana_received.iter().any(|(kind, _)| kind == "thread.updated"));
    assert!(drain(&mut stranger).await.is_empty());

    Ok(())
}

#[laravel::test]
async fn read_marker_updated_names_the_kind_of_the_conversation(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut ana = stream.connect(world.workspace.id, world.owner.id, vec![]);

    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);

    let received = drain(&mut ana).await;
    let kinds: Vec<_> = received
        .iter()
        .filter(|(kind, _)| kind == "read_marker.updated")
        .map(|(_, data)| data["kind"].clone())
        .collect();
    assert_eq!(kinds, [json!("channel"), json!("thread")]);

    Ok(())
}

#[laravel::test]
async fn show_with_a_thread_param_brings_the_parent_and_the_replies_and_opening_marks_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    let url = format!("{}?thread={}", world.channel_url(&world.general), parent.id);

    app.get(&url)
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("conversation.thread.id", thread.id)
        .equals("conversation.thread.parent.id", parent.id)
        .equals("conversation.thread.parent.body", "Raiz")
        .has_count("conversation.thread.messages", 1)
        .equals("conversation.thread.messages.0.body", "Primeira")
        .equals("conversation.thread.has_older", false)
        .has_count("conversation.messages", 1);
    let markers = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(bia.id) & ReadMarker::channel_id.eq(thread.id))
        .count()
        .await?;
    assert_eq!(markers, 0);

    Ok(())
}

#[laravel::test]
async fn show_with_a_thread_param_before_the_first_reply_has_no_thread_id(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let elsewhere = world.channel().await?;
    let foreign = root_message(&world, &app, &elsewhere, "Em outro canal").await?;

    app.get(format!("{}?thread={}", world.channel_url(&world.general), parent.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.thread.id", json!(null))
        .equals("conversation.thread.parent.id", parent.id)
        .has_count("conversation.thread.messages", 0);
    app.get(format!("{}?thread={}", world.channel_url(&world.general), foreign.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.thread", json!(null));
    assert_eq!(threads().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_member_outside_a_public_channel_reads_its_thread_but_cannot_reply(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, outside) = world.other_members().await?;
    let channel = world.channel().await?;
    let parent = root_message(&world, &app, &channel, "Raiz").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);

    app.get(format!("{}?thread={}", world.channel_url(&channel), parent.id))
        .acting_as(&outside)
        .await
        .assert_inertia()
        .equals("conversation.thread.parent.id", parent.id)
        .has_count("conversation.thread.messages", 1)
        .equals("conversation.channel.is_participant", false);
    app.post(replies_url(&world, &channel, &parent))
        .acting_as(&outside)
        .json(json!({ "body": "Entrei de fininho", "client_id": laravel::str::uuid() }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn publishing_in_a_thread_creates_the_marker_of_the_author(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;

    reply(&world, &app, &parent, "Primeira").await.assert_status(201);

    let thread = thread_of(&parent).await?;
    let marker = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(world.member.id) & ReadMarker::channel_id.eq(thread.id))
        .first_or_fail()
        .await?;
    assert_eq!(marker.last_read_sequence, Some(1));

    Ok(())
}

#[laravel::test]
async fn the_thread_summary_counts_new_replies_only_for_whoever_has_a_marker(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let (cris_user, _) = person(&world, "Cris").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    let first = reply(&world, &app, &parent, "Primeira").await;
    reply(&world, &app, &parent, "Segunda").await.assert_status(201);
    reply_as(&world, &app, &bia_user, &parent, "Da Bia", laravel::str::uuid())
        .await
        .assert_status(201);
    let page = world.channel_url(&world.general);

    app.get(&page)
        .acting_as(&cris_user)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.thread.reply_count", 3)
        .equals("conversation.messages.0.thread.unread_count", json!(null));
    app.get(&page)
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.thread.unread_count", 0);
    app.get(&page)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.thread.unread_count", 1);

    let thread = thread_of(&parent).await?;
    app.post(format!("{}/unread", world.channel_url(&thread)))
        .acting_as(&bia_user)
        .json(json!({ "message_id": first.json()["message"]["id"] }))
        .await
        .assert_status(200);
    app.get(&page)
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("conversation.messages.0.thread.unread_count", 2);
    assert_eq!(
        ReadMarker::query()
            .filter(ReadMarker::member_id.eq(bia.id) & ReadMarker::channel_id.eq(thread.id))
            .first_or_fail()
            .await?
            .last_read_sequence,
        None
    );

    Ok(())
}

#[laravel::test]
async fn a_thread_sees_its_own_deltas_and_the_root_stream_alone_does_not(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let current = CurrentMember {
        user: world.owner.clone(),
        workspace: world.workspace.clone(),
        member: world.member.clone(),
    };
    let elsewhere = world.channel().await?;

    let with_thread = current
        .open_channel_ids(Some(world.general.id), Some(thread.id))
        .await?;
    let root_only = current.open_channel_ids(Some(world.general.id), None).await?;
    let foreign_thread = current.open_channel_ids(Some(elsewhere.id), Some(thread.id)).await?;
    assert_eq!(with_thread, [world.general.id, thread.id]);
    assert_eq!(root_only, [world.general.id]);
    assert_eq!(foreign_thread, [elsewhere.id]);

    let mut opened = stream.connect(world.workspace.id, world.owner.id, with_thread);
    let mut closed = stream.connect(world.workspace.id, world.owner.id, root_only);
    let delta = app::services::workspace_stream::StreamEnvelope {
        workspace_id: world.workspace.id,
        kind: "run.delta".to_owned(),
        data: json!({}),
        user_ids: vec![world.owner.id],
        open_channel_id: Some(thread.id),
    };
    stream.publish(&delta).await?;

    assert_eq!(drain(&mut opened).await[0].0, "run.delta");
    assert!(drain(&mut closed).await.is_empty());

    Ok(())
}

#[laravel::test]
async fn removing_a_member_drops_the_markers_of_channel_threads_and_keeps_those_of_direct_threads(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia.clone())).await?;
    let in_channel = root_message(&world, &app, &world.general, "Raiz").await?;
    let in_direct = root_message(&world, &app, &direct, "Oi, Bia").await?;
    reply_as(&world, &app, &bia_user, &in_channel, "Da Bia", laravel::str::uuid())
        .await
        .assert_status(201);
    reply_as(&world, &app, &bia_user, &in_direct, "Da Bia", laravel::str::uuid())
        .await
        .assert_status(201);
    let (channel_thread, direct_thread) = (thread_of(&in_channel).await?, thread_of(&in_direct).await?);

    remove_member(&world.owner, &bia).await.expect("the member is removed");

    let markers = |thread_id: i64| async move {
        ReadMarker::query()
            .filter(ReadMarker::member_id.eq(bia.id) & ReadMarker::channel_id.eq(thread_id))
            .count()
            .await
    };
    assert_eq!(markers(channel_thread.id).await?, 0);
    assert_eq!(markers(direct_thread.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn leaving_a_channel_drops_the_markers_of_its_threads(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let channel = world.channel().await?;
    db::transaction(async |tx| join_channel(tx, &bia, &channel).await).await?;
    let other = world.channel().await?;
    db::transaction(async |tx| join_channel(tx, &bia, &other).await).await?;
    let parent = root_message(&world, &app, &channel, "Raiz").await?;
    let kept = root_message(&world, &app, &other, "Raiz").await?;
    for message in [&parent, &kept] {
        reply_as(&world, &app, &bia_user, message, "Da Bia", laravel::str::uuid())
            .await
            .assert_status(201);
    }
    let (left, stayed) = (thread_of(&parent).await?, thread_of(&kept).await?);

    app.delete(format!("{}/participation", world.channel_url(&channel)))
        .acting_as(&bia_user)
        .await
        .assert_redirect();

    let markers = |thread_id: i64| async move {
        ReadMarker::query()
            .filter(ReadMarker::member_id.eq(bia.id) & ReadMarker::channel_id.eq(thread_id))
            .count()
            .await
    };
    assert_eq!(markers(left.id).await?, 0);
    assert_eq!(markers(stayed.id).await?, 1);

    Ok(())
}

#[laravel::test]
async fn the_label_of_a_thread_adds_the_thread_suffix(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, bia) = person(&world, "Bia").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia.clone())).await?;
    let in_channel = root_message(&world, &app, &world.general, "Raiz").await?;
    let in_direct = root_message(&world, &app, &direct, "Oi, Bia").await?;
    reply(&world, &app, &in_channel, "Primeira").await.assert_status(201);
    reply(&world, &app, &in_direct, "Primeira").await.assert_status(201);
    let (channel_thread, direct_thread) = (thread_of(&in_channel).await?, thread_of(&in_direct).await?);
    let info = DirectInfo::of(&direct).await?;

    assert_eq!(
        conversation_label(&channel_thread, &world.general, world.member.id, None),
        format!("#{} · Thread", world.general.name)
    );
    assert_eq!(
        conversation_label(&direct_thread, &direct, world.member.id, Some(&info)),
        "DirectMessage com Bia · Thread"
    );
    assert_eq!(
        conversation_label(&direct_thread, &direct, i64::MAX, Some(&info)),
        "DirectMessage · Thread"
    );
    assert_eq!(
        conversation_label(&direct, &direct, world.member.id, Some(&info)),
        "DirectMessage com Bia"
    );

    Ok(())
}

async fn online_daemon(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

/// A `Message` of `agent` in `channel`, as if its `Run` had posted it.
async fn agent_message(channel: &Channel, agent: &Agent, body: &str) -> laravel::Result<Message> {
    let mut channel = Channel::find_or_fail(channel.id).await?;
    let sequence = channel.last_sequence + 1;
    update!(channel {
        last_sequence: sequence
    })
    .await?;

    create!(Message {
        channel_id: channel.id,
        agent_id: agent.id,
        sequence,
        body,
    })
    .await
}

async fn session_in(agent: &Agent, thread: &Channel) -> laravel::Result<AgentSession> {
    create!(AgentSession {
        agent_id: agent.id,
        channel_id: thread.id,
    })
    .await
}

async fn run_start(daemon: &mut FakeDaemon) -> (i64, String) {
    let Some(ServerMessage::RunStart { run_id, input, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };

    (run_id, input)
}

async fn runs_in(thread: &Channel) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::channel_id.eq(thread.id))
        .order_by(Run::id)
        .get()
        .await
}

#[laravel::test]
async fn a_reply_without_a_mention_runs_the_agent_of_the_parent_with_the_parent_in_its_input(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = online_daemon(&world).await;
    let parent = agent_message(&world.general, &agent, "Revisei o PR").await?;

    reply(&world, &app, &parent, "Pode detalhar?").await.assert_status(201);

    let thread = thread_of(&parent).await?;
    let (run_id, input) = run_start(&mut daemon).await;
    let run = Run::find_or_fail(run_id).await?;
    assert_eq!((run.agent_id, run.channel_id), (agent.id, thread.id));
    assert_eq!(Message::find_or_fail(run.message_id).await?.channel_id, thread.id);
    assert!(input.starts_with(&format!("You are @revisor in a thread of #{}.\n", world.general.name)));
    assert!(input.contains("Answer the new messages. Your final text is posted in the thread as your reply."));
    let parent_at = input
        .find("## The message this thread replies to\n")
        .expect("the parent section");
    assert!(input[parent_at..].contains("Revisei o PR"));
    assert!(parent_at < input.find("## New messages\n").expect("the trigger section"));
    assert!(input.contains("Pode detalhar?"));
    assert!(!input.contains("thread:") && !input.contains("Messages that mention you"));

    Ok(())
}

#[laravel::test]
async fn a_thread_with_two_agents_needs_a_mention_and_each_first_run_brings_the_parent(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let a = world.agent("revisor", "/r/a").await?;
    let b = world.agent("implementador", "/r/b").await?;
    let mut daemon = online_daemon(&world).await;
    let parent = root_message(&world, &app, &world.general, "Raiz da Ana").await?;

    reply(&world, &app, &parent, "@revisor comece").await.assert_status(201);
    let (_, first) = run_start(&mut daemon).await;
    assert!(first.contains("## The message this thread replies to\n"));
    let thread = thread_of(&parent).await?;
    session_in(&b, &thread).await?;

    reply(&world, &app, &parent, "e agora?").await.assert_status(201);
    assert_eq!(runs_in(&thread).await?.len(), 1);

    reply(&world, &app, &parent, "@implementador vai")
        .await
        .assert_status(201);
    let (run_id, input) = run_start(&mut daemon).await;
    let run = Run::find_or_fail(run_id).await?;
    assert_eq!((run.agent_id, run.channel_id), (b.id, thread.id));
    assert!(input.contains("## The message this thread replies to\n"));
    assert!(input.contains("Raiz da Ana"));
    assert_eq!(runs_in(&thread).await?.len(), 2);
    assert_eq!(runs_of(&a).await?.len(), 1);

    Ok(())
}

#[laravel::test]
async fn an_agent_removed_from_the_channel_leaves_the_other_one_to_answer_without_a_mention(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let a = world.agent("revisor", "/r/a").await?;
    let b = world.agent("implementador", "/r/b").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    for agent in [&a, &b] {
        session_in(agent, &thread).await?;
    }
    reply(&world, &app, &parent, "Sem menção").await.assert_status(201);
    assert!(runs_in(&thread).await?.is_empty());

    remove_agent(&world.general, &a)
        .await
        .expect("an Agent that is not the Maestro leaves");
    reply(&world, &app, &parent, "Agora sim").await.assert_status(201);

    let runs = runs_in(&thread).await?;
    assert_eq!(runs.iter().map(|run| run.agent_id).collect::<Vec<_>>(), [b.id]);

    Ok(())
}

#[laravel::test]
async fn a_reply_starts_no_run_without_an_agent_of_the_thread_or_for_an_agent_outside_the_channel(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r/a").await?;
    let outsider = world.agent_outside("fora", "/r/b").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz de um Member").await?;

    reply(&world, &app, &parent, "Sem Agent").await.assert_status(201);
    reply(&world, &app, &parent, "@fora venha").await.assert_status(201);
    reply(&world, &app, &parent, "@inexistente venha")
        .await
        .assert_status(201);

    assert_eq!(Run::query().count().await?, 0);
    assert_eq!(runs_of(&outsider).await?.len(), 0);

    Ok(())
}

#[laravel::test]
async fn a_single_agent_with_a_session_answers_a_reply_without_a_mention(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz de um Member").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    session_in(&agent, &thread).await?;

    reply(&world, &app, &parent, "Segunda").await.assert_status(201);

    let runs = runs_in(&thread).await?;
    assert_eq!(runs.iter().map(|run| run.agent_id).collect::<Vec<_>>(), [agent.id]);

    Ok(())
}

#[laravel::test]
async fn every_reply_in_the_thread_of_a_direct_message_with_an_agent_triggers_it(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent_outside("revisor", "/r").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent.clone())).await?;
    let parent = root_message(&world, &app, &direct, "Oi").await?;

    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    reply(&world, &app, &parent, "Segunda").await.assert_status(201);

    let thread = thread_of(&parent).await?;
    let runs = runs_in(&thread).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].agent_id, agent.id);
    let triggers = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(runs[0].id))
        .count()
        .await?;
    assert_eq!(triggers, 2);

    Ok(())
}

#[laravel::test]
async fn a_thread_of_a_direct_message_between_members_starts_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let (_, bia) = person(&world, "Bia").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia)).await?;
    let parent = root_message(&world, &app, &direct, "Oi, Bia").await?;

    reply(&world, &app, &parent, "@revisor venha").await.assert_status(201);

    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_message_of_the_agent_in_the_queue_updates_the_thread_summary(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let parent = agent_message(&world.general, &agent, "Revisei").await?;
    let events = event::fake();

    reply(&world, &app, &parent, "Detalhe?").await.assert_status(201);

    events.assert_dispatched_times::<ThreadUpdated>(2);
    events.assert_dispatched_where::<ThreadUpdated>(|event| {
        event.payload.reply_count == 2 && event.payload.parent_message_id == parent.id
    });

    Ok(())
}

#[laravel::test]
async fn removing_the_agent_from_the_channel_stops_its_run_in_the_thread(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    reply(&world, &app, &parent, "@revisor veja").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    assert_eq!(runs_in(&thread).await?[0].status, RunStatus::Queued);

    remove_agent(&world.general, &agent)
        .await
        .expect("an Agent that is not the Maestro leaves");

    assert_eq!(runs_in(&thread).await?[0].status, RunStatus::Stopped);

    Ok(())
}

#[laravel::test]
async fn removing_a_member_stops_the_runs_in_the_threads_of_their_agent_direct_messages(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent_outside("revisor", "/r").await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let direct = open_direct_message(&bia, DirectTarget::Agent(agent)).await?;
    let said = world.say_as(&app, &bia_user, &direct, "Oi", laravel::str::uuid()).await;
    said.assert_status(201);
    let parent = Message::find_or_fail(said.json()["message"]["id"].as_i64().expect("a message id")).await?;
    reply_as(&world, &app, &bia_user, &parent, "Na Thread", laravel::str::uuid())
        .await
        .assert_status(201);
    let thread = thread_of(&parent).await?;
    assert_eq!(runs_in(&thread).await?[0].status, RunStatus::Queued);

    remove_member(&world.owner, &bia).await.expect("the member is removed");

    assert_eq!(runs_in(&thread).await?[0].status, RunStatus::Stopped);
    assert_eq!(runs_in(&direct).await?[0].status, RunStatus::Stopped);

    Ok(())
}

/// The `Run` of `revisor` started in the `Thread` of `root`, where `talker` mentions it, and the approval it asks.
struct Asked {
    world: World,
    parent: Message,
    approval: ApprovalRequest,
    _daemon: FakeDaemon,
}

async fn asked_in(app: &Application, world: World, root: &Channel, talker: &User) -> laravel::Result<Asked> {
    let agent = world.agent_outside("revisor", "/r").await?;
    world.enroll(root, &agent).await?;
    let mut daemon = online_daemon(&world).await;
    let said = world.say_as(app, talker, root, "Raiz", laravel::str::uuid()).await;
    said.assert_status(201);
    let parent = Message::find_or_fail(said.json()["message"]["id"].as_i64().expect("a message id")).await?;
    reply_as(&world, app, talker, &parent, "@revisor veja", laravel::str::uuid())
        .await
        .assert_status(201);
    let (run_id, _) = run_start(&mut daemon).await;
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence: 1,
            event: RunEvent::ApprovalRequested(ApprovalAsk {
                key: "call-1".to_owned(),
                part: Some(0),
                action: ApprovalAction::Command {
                    command: "npm test".to_owned(),
                },
                reason: None,
                session_rules: Vec::new(),
            }),
        })
        .await;
    daemon.recv().await.expect("the ack");
    let approval = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.eq(run_id))
        .first_or_fail()
        .await?;

    Ok(Asked {
        world,
        parent,
        approval,
        _daemon: daemon,
    })
}

async fn participant(world: &World, channel: &Channel) -> laravel::Result<User> {
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, channel).await).await?;

    User::find_or_fail(member.user_id).await
}

#[laravel::test]
async fn the_approval_of_a_run_in_a_thread_names_the_thread_and_shows_the_public_root_to_the_device_owner(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let public = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let inside = participant(&world, &public).await?;
    let events = event::fake();

    let asked = asked_in(&app, world, &public, &inside).await?;

    let thread = thread_of(&asked.parent).await?;
    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event.groups.iter().any(|(users, payload)| {
            users == &[asked.world.owner.id]
                && payload.channel.as_ref().is_some_and(|channel| channel.id == public.id)
                && payload.thread_id == Some(thread.id)
                && payload.thread_parent_message_id == Some(asked.parent.id)
                && payload.conversation_label == format!("#{} · Thread", public.name)
                && payload.conversation_kind == ConversationKind::Channel
        })
    });

    Ok(())
}

#[laravel::test]
async fn the_device_owner_outside_a_private_root_sees_channel_privado_and_no_thread_ids(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let private = Channel::factory()
        .private()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let inside = participant(&world, &private).await?;
    let events = event::fake();

    let asked = asked_in(&app, world, &private, &inside).await?;

    events.assert_dispatched_where::<ApprovalUpdated>(|event| {
        event.groups.iter().any(|(users, payload)| {
            users == &[asked.world.owner.id]
                && payload.channel.is_none()
                && payload.conversation_label == "Channel privado"
                && payload.thread_id.is_none()
                && payload.thread_parent_message_id.is_none()
        }) && event.groups.iter().any(|(users, payload)| {
            users == &[inside.id]
                && payload.thread_parent_message_id == Some(asked.parent.id)
                && payload.conversation_label == format!("#{} · Thread", private.name)
        })
    });

    Ok(())
}

#[laravel::test]
async fn the_shell_lists_the_approval_of_a_thread_for_a_participant_of_the_root(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let public = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .create()
        .await?;
    let inside = participant(&world, &public).await?;
    let asked = asked_in(&app, world, &public, &inside).await?;
    let mut grant = DeviceGrant::find_or_fail(asked.world.grant.id).await?;
    update!(grant {
        approvals_locked: false
    })
    .await?;

    app.get(asked.world.channel_url(&public))
        .acting_as(&inside)
        .await
        .assert_inertia()
        .has_count("shell.attention", 1)
        .equals("shell.attention.0.id", asked.approval.id)
        .equals("shell.attention.0.channel.id", public.id)
        .equals("shell.attention.0.thread_parent_message_id", asked.parent.id)
        .equals(
            "shell.attention.0.conversation_label",
            format!("#{} · Thread", public.name),
        );

    Ok(())
}

#[laravel::test]
async fn the_approval_label_of_a_thread_of_a_direct_message_follows_the_viewer_member(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent_outside("revisor", "/r").await?;
    let (bia_user, bia) = person(&world, "Bia").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Member(bia.clone())).await?;
    let parent = root_message(&world, &app, &direct, "Oi, Bia").await?;
    reply(&world, &app, &parent, "Primeira").await.assert_status(201);
    let thread = thread_of(&parent).await?;
    let reply_message = Message::query()
        .filter(Message::channel_id.eq(thread.id))
        .first_or_fail()
        .await?;
    let run = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &thread)
        .for_(Run::message, &reply_message)
        .create()
        .await?;
    let approval = create!(ApprovalRequest {
        run_id: run.id,
        message_id: run.message_id,
        key: "call-1",
        kind: ApprovalKind::Command,
        action: Json(ApprovalAction::Command {
            command: "ls".to_owned()
        }),
        state: ApprovalState::Pending,
        expires_at: laravel::now() + 30.minutes(),
        device_name: "mac-da-ana",
        root: "/r",
    })
    .await?;
    let context = ApprovalContext::of_run(&run).await?;

    let seen_by = |member: &Member, user_id: i64| {
        ApprovalPayload::for_viewer(&approval, &context, user_id, member.id, true).conversation_label
    };

    assert_eq!(seen_by(&bia, bia_user.id), "DirectMessage com Ana · Thread");
    assert_eq!(seen_by(&world.member, world.owner.id), "DirectMessage com Bia · Thread");

    Ok(())
}

#[laravel::test]
async fn the_queue_of_the_agent_names_the_thread_for_a_participant_of_the_channel(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let third = participant(&world, &world.general).await?;
    let parent = root_message(&world, &app, &world.general, "Raiz").await?;
    reply(&world, &app, &parent, "@revisor veja").await.assert_status(201);

    app.get(format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id))
        .acting_as(&third)
        .await
        .assert_inertia()
        .has_count("queue", 1)
        .equals(
            "queue.0.conversation_label",
            format!("Thread em #{}", world.general.name),
        )
        .equals("queue.0.root_id", world.general.id)
        .equals("queue.0.thread_parent_message_id", parent.id);

    Ok(())
}

#[laravel::test]
async fn the_queue_label_of_a_thread_names_its_root(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent_outside("revisor", "/r").await?;
    let direct = open_direct_message(&world.member, DirectTarget::Agent(agent)).await?;
    let in_channel = root_message(&world, &app, &world.general, "Raiz").await?;
    let in_direct = root_message(&world, &app, &direct, "Oi").await?;
    reply(&world, &app, &in_channel, "Primeira").await.assert_status(201);
    reply(&world, &app, &in_direct, "Primeira").await.assert_status(201);

    assert_eq!(
        queue_label(&thread_of(&in_channel).await?, &world.general),
        format!("Thread em #{}", world.general.name)
    );
    assert_eq!(
        queue_label(&thread_of(&in_direct).await?, &direct),
        "Thread em DirectMessage"
    );

    Ok(())
}

#[laravel::test]
async fn the_drawer_props_list_the_agents_that_answer_without_a_mention(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let a = world.agent("revisor", "/r/a").await?;
    let b = world.agent("implementador", "/r/b").await?;
    let by_member = root_message(&world, &app, &world.general, "Raiz do Member").await?;
    let by_agent = agent_message(&world.general, &a, "Raiz do Agent").await?;
    let page = |parent: &Message| format!("{}?thread={}", world.channel_url(&world.general), parent.id);

    app.get(page(&by_member))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.thread.agent_ids", json!([]));
    app.get(page(&by_agent))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.thread.agent_ids", json!([a.id]));

    reply(&world, &app, &by_member, "@implementador vai")
        .await
        .assert_status(201);
    let thread = thread_of(&by_member).await?;
    session_in(&a, &thread).await?;
    app.get(page(&by_member))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.thread.agent_ids", json!([b.id, a.id]));

    Ok(())
}
