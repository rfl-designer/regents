use app::actions::attention::Attention;
use app::actions::channels::join_channel;
use app::actions::mentions::handle_of;
use app::actions::notification_levels::choose;
use app::actions::push_notifications::subscribe;
use app::actions::read_markers::{mention_counts, unread_mentions};
use app::events::MessageUpdated;
use app::jobs::PushMessage;
use app::models::{
    Attachment, Channel, ChannelVisibility, Member, MemberRole, Message, NotificationLevel, Run, RunStatus, RunTrigger,
    User,
};
use app::services::workspace_stream::WorkspaceStream;
use laravel::db;
use laravel::event;
use laravel::model::create;
use laravel::queue;
use laravel::storage;
use laravel::task;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

use crate::support::browser::Browser;
use crate::support::world::{World, run_count, runs_of, world};

fn message_url(world: &World, channel: &Channel, id: i64) -> String {
    format!("{}/messages/{id}", world.channel_url(channel))
}

async fn say(app: &Application, world: &World, user: &User, channel: &Channel, body: &str) -> laravel::Result<i64> {
    let response = world.say_as(app, user, channel, body, laravel::str::uuid()).await;
    response.assert_status(201);

    Ok(response.json()["message"]["id"].as_i64().expect("a message id"))
}

async fn edit(app: &Application, world: &World, user: &User, id: i64, body: &str) -> TestResponse {
    app.patch(message_url(world, &world.general, id))
        .acting_as(user)
        .json(json!({ "body": body }))
        .await
}

async fn remove(app: &Application, world: &World, user: &User, id: i64) -> TestResponse {
    app.delete(message_url(world, &world.general, id)).acting_as(user).await
}

/// A `Member` of `general` with `role`.
async fn person(world: &World, role: MemberRole) -> laravel::Result<(User, Member)> {
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .state(move |member, _| member.role(role))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    Ok((User::find_or_fail(member.user_id).await?, member))
}

/// An `Attachment` of the owner with bytes on the `attachments` disk, linked to `message_id`.
async fn file_of(world: &World, message_id: i64, name: &str, on_disk: bool) -> laravel::Result<Attachment> {
    let path = format!("{}/{}", world.workspace.id, laravel::str::uuid());
    if on_disk {
        storage::disk("attachments")?.put(&path, "bytes").await?;
    }
    let attachment = create!(Attachment {
        workspace_id: world.workspace.id,
        member_id: world.member.id,
        name: name,
        size: 5,
        content_type: "application/pdf",
        path: path,
        message_id: message_id,
    })
    .await?;
    db::query!("UPDATE messages SET file_names = {name} WHERE id = {message_id}")
        .statement()
        .await?;

    Ok(attachment)
}

#[laravel::test]
async fn the_author_edits_the_text_and_the_message_says_so(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let events = event::fake();
    let id = say(&app, &world, &world.owner, &world.general, "texto antigo").await?;

    let response = edit(&app, &world, &world.owner, id, "texto novo").await;

    response
        .assert_status(200)
        .assert_json_path("message.body", "texto novo");
    let message = Message::find_or_fail(id).await?;
    assert_eq!(message.body, "texto novo");
    assert!(message.edited_at.is_some());
    assert_eq!(message.deleted_at, None);
    events.assert_dispatched_times::<MessageUpdated>(1);
    events.assert_dispatched_where::<MessageUpdated>(|event| {
        event.payload.id == id && event.payload.body == "texto novo" && event.payload.edited_at.is_some()
    });

    Ok(())
}

#[laravel::test]
async fn only_the_member_who_wrote_it_edits(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (member_user, _) = person(&world, MemberRole::Member).await?;
    let (admin_user, _) = person(&world, MemberRole::Admin).await?;
    world.agent("revisor", "/r").await?;
    let by_member = say(&app, &world, &member_user, &world.general, "da pessoa").await?;
    say(&app, &world, &world.owner, &world.general, "@revisor oi").await?;
    let by_agent = Message::query()
        .filter(Message::agent_id.is_not_null())
        .first_or_fail()
        .await?
        .id;

    for (user, id) in [
        (&world.owner, by_member),
        (&admin_user, by_member),
        (&world.owner, by_agent),
        (&member_user, by_agent),
    ] {
        edit(&app, &world, user, id, "trocado").await.assert_status(403);
    }

    assert_eq!(Message::find_or_fail(by_member).await?.body, "da pessoa");
    assert_eq!(Message::find_or_fail(by_agent).await?.edited_at, None);
    edit(&app, &world, &member_user, by_member, "   ")
        .await
        .assert_status(422);

    Ok(())
}

#[laravel::test]
async fn a_deleted_message_is_not_edited_and_a_stranger_does_not_find_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let id = say(&app, &world, &world.owner, &world.general, "vai sumir").await?;
    remove(&app, &world, &world.owner, id).await.assert_status(200);

    edit(&app, &world, &world.owner, id, "volta").await.assert_status(404);

    let message = Message::find_or_fail(id).await?;
    assert_eq!((message.body.as_str(), message.edited_at), ("", None));
    let (_, outside) = world.other_members().await?;
    let private = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &world.member, &private).await).await?;
    let secret = say(&app, &world, &world.owner, &private, "privado").await?;
    app.patch(message_url(&world, &private, secret))
        .acting_as(&outside)
        .json(json!({ "body": "x" }))
        .await
        .assert_status(404);

    Ok(())
}

#[laravel::test]
async fn editing_in_a_mention_triggers_no_run_push_or_attention(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia_user, bia) = person(&world, MemberRole::Member).await?;
    world.agent("nora", "/r").await?;
    let queue = queue::fake();
    choose(&world.member, &world.general, NotificationLevel::All).await?;
    let id = say(&app, &world, &bia_user, &world.general, "oi pessoal").await?;
    let jobs_before = queue.pushed::<PushMessage>().len();
    let attention_before = Attention::of(&world.member, &world.owner).await?.count();
    assert_eq!(jobs_before, 1, "the first Message did queue a push");
    assert_eq!(run_count(RunStatus::Queued).await?, 0);

    edit(&app, &world, &bia_user, id, "oi @nora, olhe isto")
        .await
        .assert_status(200);

    assert_eq!(Run::query().count().await?, 0, "no Run");
    assert_eq!(RunTrigger::query().count().await?, 0);
    assert_eq!(queue.pushed::<PushMessage>().len(), jobs_before, "no push");
    assert_eq!(
        Attention::of(&world.member, &world.owner).await?.count(),
        attention_before,
        "no attention"
    );
    assert_eq!(Message::find_or_fail(id).await?.member_id, Some(bia.id));

    Ok(())
}

#[laravel::test]
async fn deleting_leaves_no_text_no_row_of_file_and_no_bytes(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;
    let events = event::fake();
    let id = say(&app, &world, &world.owner, &world.general, "o balanço secreto").await?;
    let kept = file_of(&world, id, "balanco-secreto.pdf", true).await?;
    let missing = file_of(&world, id, "ja-sumiu.pdf", false).await?;

    let response = remove(&app, &world, &world.owner, id).await;

    response
        .assert_status(200)
        .assert_json_path("message.body", "")
        .assert_json_path("message.attachments", json!([]));
    let message = Message::find_or_fail(id).await?;
    assert_eq!((message.body.as_str(), message.file_names.as_str()), ("", ""));
    assert!(message.deleted_at.is_some());
    assert_eq!(message.deleted_by, Some(world.member.id));
    assert_eq!(
        Attachment::query()
            .filter(Attachment::message_id.eq(id))
            .count()
            .await?,
        0
    );
    disk.assert_missing(&kept.path).await;
    disk.assert_missing(&missing.path).await;
    events.assert_dispatched_where::<MessageUpdated>(|event| {
        event.payload.id == id && event.payload.body.is_empty() && event.payload.deleted_at.is_some()
    });

    remove(&app, &world, &world.owner, id).await.assert_status(200);
    events.assert_dispatched_times::<MessageUpdated>(1);
    assert_eq!(Message::find_or_fail(id).await?.deleted_at, message.deleted_at);

    Ok(())
}

#[laravel::test]
async fn the_author_deletes_the_own_and_the_moderation_deletes_any(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (member_user, _) = person(&world, MemberRole::Member).await?;
    let (other_user, _) = person(&world, MemberRole::Member).await?;
    let (admin_user, admin) = person(&world, MemberRole::Admin).await?;
    world.agent("revisor", "/r").await?;
    let own = say(&app, &world, &member_user, &world.general, "minha").await?;
    let theirs = say(&app, &world, &member_user, &world.general, "de outra pessoa").await?;
    let moderated = say(&app, &world, &member_user, &world.general, "moderada").await?;
    say(&app, &world, &world.owner, &world.general, "@revisor oi").await?;
    let by_agent = Message::query()
        .filter(Message::agent_id.is_not_null())
        .first_or_fail()
        .await?
        .id;

    remove(&app, &world, &other_user, theirs).await.assert_status(403);
    remove(&app, &world, &member_user, by_agent).await.assert_status(403);
    remove(&app, &world, &member_user, own).await.assert_status(200);
    remove(&app, &world, &admin_user, moderated).await.assert_status(200);
    remove(&app, &world, &world.owner, by_agent).await.assert_status(200);

    assert_eq!(Message::find_or_fail(theirs).await?.deleted_at, None);
    assert_eq!(Message::find_or_fail(moderated).await?.deleted_by, Some(admin.id));
    let reply = Message::find_or_fail(by_agent).await?;
    assert_eq!(
        (reply.deleted_by, reply.edited_at),
        (Some(world.member.id), None),
        "the Owner moderates the Agent and does not edit it"
    );
    remove(&app, &world, &world.owner, own).await.assert_status(200);

    Ok(())
}

#[laravel::test]
async fn the_marker_and_the_thread_of_a_deleted_message_stay(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let parent = say(&app, &world, &world.owner, &world.general, "raiz da conversa").await?;
    app.post(format!(
        "{}/messages/{parent}/replies",
        world.channel_url(&world.general)
    ))
    .acting_as(&world.owner)
    .json(json!({ "body": "resposta", "client_id": laravel::str::uuid() }))
    .await
    .assert_status(201);

    remove(&app, &world, &world.owner, parent).await.assert_status(200);

    let thread = Channel::query()
        .filter(Channel::parent_message_id.eq(parent))
        .first_or_fail()
        .await?;
    assert_eq!(
        Message::query()
            .filter(Message::channel_id.eq(thread.id))
            .count()
            .await?,
        1
    );
    let page = app
        .get(format!("{}/messages", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .await;
    page.assert_status(200);
    let shown = &page.json()["messages"][0];
    assert_eq!(shown["body"], "");
    assert!(shown["deleted_at"].is_string());
    assert_eq!(shown["author"]["name"], "Ana");
    assert_eq!(shown["thread"]["reply_count"], 1);

    Ok(())
}

#[laravel::test]
async fn deleting_cancels_the_queued_run_whose_only_trigger_it_was(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let only = say(&app, &world, &world.owner, &world.general, "@revisor um").await?;

    remove(&app, &world, &world.owner, only).await.assert_status(200);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Stopped);
    assert!(runs[0].finished_at.is_some());

    Ok(())
}

#[laravel::test]
async fn a_queued_run_with_another_trigger_goes_on_with_the_current_text(app: Application) -> laravel::Result<()> {
    use crate::support::fake_daemon::FakeDaemon;
    use app::actions::device_channel::Presence;
    use regents_protocol::channel::ServerMessage;

    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let first = say(&app, &world, &world.owner, &world.general, "@revisor primeiro").await?;
    let second = say(&app, &world, &world.owner, &world.general, "@revisor segundo").await?;
    let third = say(&app, &world, &world.owner, &world.general, "@revisor terceiro").await?;
    file_of(&world, first, "do-primeiro.pdf", true).await?;
    file_of(&world, second, "do-segundo.pdf", true).await?;
    assert_eq!(
        runs_of(&agent).await?.len(),
        1,
        "the second and third join the queued Run"
    );

    remove(&app, &world, &world.owner, first).await.assert_status(200);
    edit(&app, &world, &world.owner, second, "@revisor segundo, corrigido")
        .await
        .assert_status(200);
    remove(&app, &world, &world.owner, third).await.assert_status(200);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs[0].status, RunStatus::Queued, "the second is a trigger still");
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    let Some(ServerMessage::RunStart { input, attachments, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    assert!(input.contains("@revisor segundo, corrigido"), "{input}");
    let names: Vec<&str> = attachments.iter().map(|file| file.name.as_str()).collect();
    assert_eq!(names, ["do-segundo.pdf"], "the list omits the files of the deleted");
    for gone in ["primeiro", "terceiro", "@revisor segundo\n"] {
        assert!(!input.contains(gone), "{gone}: {input}");
    }

    Ok(())
}

#[laravel::test]
async fn the_change_reaches_the_other_browsers_through_the_stream(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (reader, _) = person(&world, MemberRole::Member).await?;
    let id = say(&app, &world, &world.owner, &world.general, "antes").await?;
    let stream = app.resolve::<WorkspaceStream>().await;
    let mut connection = stream.connect(world.workspace.id, reader.id, vec![]);

    edit(&app, &world, &world.owner, id, "depois").await.assert_status(200);
    remove(&app, &world, &world.owner, id).await.assert_status(200);

    let mut next = async || {
        task::timeout(2.seconds(), connection.receiver.recv())
            .await
            .expect("the stream delivers within 2 s")
            .expect("an envelope")
    };
    let edited = next().await;
    assert_eq!(edited.kind, "message.updated");
    assert_eq!(edited.data["id"], json!(id));
    assert_eq!(edited.data["body"], "depois");
    assert!(edited.data["edited_at"].is_string());
    let deleted = next().await;
    assert_eq!(deleted.kind, "message.updated");
    assert_eq!(deleted.data["body"], "");
    assert!(deleted.data["deleted_at"].is_string());

    Ok(())
}

async fn mentioned_reader(world: &World) -> laravel::Result<(User, Member, String)> {
    let (user, member) = person(world, MemberRole::Member).await?;
    let handle = handle_of(&user.name, &user.email, member.id);

    Ok((user, member, handle))
}

#[laravel::test]
async fn a_mention_added_by_an_edit_counts_for_no_one_and_the_original_one_stays(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member, handle) = mentioned_reader(&world).await?;
    let added = say(&app, &world, &world.owner, &world.general, "oi pessoal").await?;
    let original = say(&app, &world, &world.owner, &world.general, &format!("oi @{handle}")).await?;
    assert_eq!(
        mention_counts(bia_member.id, &handle).await?.get(&world.general.id),
        Some(&1)
    );

    edit(&app, &world, &world.owner, added, &format!("agora @{handle}"))
        .await
        .assert_status(200);
    edit(&app, &world, &world.owner, original, "sem a menção")
        .await
        .assert_status(200);

    let counts = mention_counts(bia_member.id, &handle).await?;
    assert_eq!(counts.get(&world.general.id), Some(&1), "only the original counts");
    assert_eq!(
        unread_mentions(bia_member.id, &handle).await?[&world.general.id],
        vec![original]
    );
    let items = Attention::of(&bia_member, &bia).await?;
    assert!(matches!(
        items.items.as_slice(),
        [app::actions::attention::AttentionItem::Mention { count: 1, .. }]
    ));

    remove(&app, &world, &world.owner, original).await.assert_status(200);
    assert!(
        mention_counts(bia_member.id, &handle).await?.is_empty(),
        "a deletion clears it"
    );

    Ok(())
}

#[laravel::test]
async fn the_push_that_runs_after_an_edit_with_a_mention_does_not_warn_the_member(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member, handle) = mentioned_reader(&world).await?;
    let browser = Browser::new();
    subscribe(
        &bia,
        "https://push.test/send/Bia",
        &browser.p256dh,
        &browser.auth,
        "Chrome",
    )
    .await?;
    choose(&bia_member, &world.general, NotificationLevel::Mentions).await?;
    let http = laravel::http::client::fake().with("push.test/*", 201);
    let id = say(&app, &world, &world.owner, &world.general, "oi pessoal").await?;

    edit(&app, &world, &world.owner, id, &format!("oi @{handle}"))
        .await
        .assert_status(200);
    app.job(PushMessage {
        message_id: id,
        member_id: bia_member.id,
    })
    .await
    .assert_succeeded();

    assert!(http.sent().is_empty(), "no push for a mention that came by an edit");

    Ok(())
}
