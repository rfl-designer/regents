use app::actions::attachments::purge_orphans;
use app::actions::members::remove_member;
use app::actions::workspaces::create_workspace;
use app::models::{Attachment, Channel, ChannelVisibility, Member, Message, User, Workspace};
use laravel::db;
use laravel::http::client::Attachment as Upload;
use laravel::model::create;
use laravel::storage;
use laravel::stream::TryStreamExt;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

use crate::support::world::{World, world};

const PNG: &str = "image/png";

fn upload_url(world: &World, channel: &Channel) -> String {
    format!("{}/attachments", world.channel_url(channel))
}

fn access_url(workspace: &Workspace, attachment: &Attachment) -> String {
    format!("/workspaces/{}/attachments/{}", workspace.id, attachment.id)
}

async fn upload(app: &Application, world: &World, user: &User, channel: &Channel, file: Upload) -> TestResponse {
    app.post(upload_url(world, channel))
        .acting_as(user)
        .attach("file", file)
        .await
}

async fn publish(
    app: &Application,
    world: &World,
    user: &User,
    channel: &Channel,
    body: &str,
    ids: &[i64],
) -> TestResponse {
    app.post(format!("{}/messages", world.channel_url(channel)))
        .acting_as(user)
        .json(json!({ "body": body, "client_id": laravel::str::uuid(), "attachment_ids": ids }))
        .await
}

/// An `Attachment` of `member` with bytes on the disk, as the upload leaves it.
async fn stored(
    workspace: &Workspace,
    member: &Member,
    name: &str,
    content_type: &str,
    age: laravel::time::Span,
) -> laravel::Result<Attachment> {
    let path = format!("{}/{}", workspace.id, laravel::str::uuid());
    storage::disk("attachments")?.put(&path, "bytes").await?;

    create!(Attachment {
        workspace_id: workspace.id,
        member_id: member.id,
        name: name,
        size: 5,
        content_type: content_type,
        path: path,
        created_at: laravel::now().timestamp() - age,
    })
    .await
}

async fn link(attachment: &Attachment, message: &Message) -> laravel::Result<()> {
    let (message_id, id) = (message.id, attachment.id);
    db::query!("UPDATE attachments SET message_id = {message_id} WHERE id = {id}")
        .statement()
        .await?;

    Ok(())
}

async fn private_channel(world: &World) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    db::transaction(async |tx| app::actions::channels::join_channel(tx, &world.member, &channel).await).await?;

    Ok(channel)
}

#[laravel::test]
async fn upload_keeps_the_bytes_under_a_random_name_and_returns_the_metadata(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;

    let response = upload(
        &app,
        &world,
        &world.owner,
        &world.general,
        Upload::fake_image("fotos/print do erro.png", 40, 20),
    )
    .await;

    response
        .assert_status(201)
        .assert_json_path("attachment.name", "print do erro.png")
        .assert_json_path("attachment.content_type", PNG)
        .assert_json_path("attachment.width", 40)
        .assert_json_path("attachment.height", 20);
    let attachment = Attachment::query().first_or_fail().await?;
    assert_eq!(attachment.message_id, None);
    assert_eq!(attachment.member_id, Some(world.member.id));
    assert_eq!(attachment.workspace_id, world.workspace.id);
    assert!(attachment.path.starts_with(&format!("{}/", world.workspace.id)));
    assert!(!attachment.path.contains("print"));
    disk.assert_exists(&attachment.path).await;
    assert!(attachment.size > 0);
    assert_eq!(
        u64::try_from(attachment.size).unwrap(),
        disk.size(&attachment.path).await?
    );
    response
        .assert_json_path("attachment.id", attachment.id)
        .assert_json_path("attachment.url", access_url(&world.workspace, &attachment));

    Ok(())
}

#[laravel::test]
async fn a_file_over_25_mb_is_refused_and_leaves_nothing(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;

    upload(
        &app,
        &world,
        &world.owner,
        &world.general,
        Upload::fake("grande.bin", 25 * 1024 + 1),
    )
    .await
    .assert_invalid(&["file"]);
    upload(
        &app,
        &world,
        &world.owner,
        &world.general,
        Upload::fake("enorme.bin", 27 * 1024),
    )
    .await
    .assert_status(413);
    let at_the_limit = upload(
        &app,
        &world,
        &world.owner,
        &world.general,
        Upload::fake("limite.bin", 25 * 1024),
    )
    .await;

    at_the_limit.assert_status(201);
    assert_eq!(Attachment::query().count().await?, 1);
    let files: Vec<String> = disk.all_files("").try_collect().await?;
    assert_eq!(files.len(), 1);

    Ok(())
}

#[laravel::test]
async fn only_a_participant_uploads(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let (_, outside) = world.other_members().await?;

    upload(&app, &world, &outside, &world.general, Upload::fake("a.bin", 1))
        .await
        .assert_not_found();

    assert_eq!(Attachment::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn publishing_links_the_attachments_and_the_payload_lists_them(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let first = stored(&world.workspace, &world.member, "a.png", PNG, 1.minutes()).await?;
    let second = stored(&world.workspace, &world.member, "b.pdf", "application/pdf", 1.minutes()).await?;

    let response = publish(
        &app,
        &world,
        &world.owner,
        &world.general,
        "Veja",
        &[first.id, second.id],
    )
    .await;

    response.assert_status(201);
    let message = Message::query().first_or_fail().await?;
    for attachment in [&first, &second] {
        assert_eq!(
            Attachment::find_or_fail(attachment.id).await?.message_id,
            Some(message.id)
        );
    }
    response
        .assert_json_count_at("message.attachments", 2)
        .assert_json_path("message.attachments.0.id", first.id)
        .assert_json_path("message.attachments.0.name", "a.png")
        .assert_json_path("message.attachments.0.url", access_url(&world.workspace, &first))
        .assert_json_path("message.attachments.1.content_type", "application/pdf");
    let page = app
        .get(format!("{}/messages", world.channel_url(&world.general)))
        .acting_as(&world.owner)
        .await;
    page.assert_json_count_at("messages.0.attachments", 2);

    Ok(())
}

#[laravel::test]
async fn a_message_may_have_only_attachments_but_not_nothing(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let file = stored(&world.workspace, &world.member, "a.png", PNG, 1.minutes()).await?;

    publish(&app, &world, &world.owner, &world.general, "", &[])
        .await
        .assert_invalid(&["body"]);
    publish(&app, &world, &world.owner, &world.general, "  ", &[])
        .await
        .assert_invalid(&["body"]);
    publish(&app, &world, &world.owner, &world.general, "", &[file.id])
        .await
        .assert_status(201)
        .assert_json_path("message.body", "")
        .assert_json_count_at("message.attachments", 1);

    Ok(())
}

#[laravel::test]
async fn eleven_attachments_are_refused_and_ten_are_linked(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let mut ids = Vec::new();
    for index in 0..11 {
        ids.push(
            stored(
                &world.workspace,
                &world.member,
                &format!("{index}.txt"),
                "text/plain",
                1.minutes(),
            )
            .await?
            .id,
        );
    }

    publish(&app, &world, &world.owner, &world.general, "Muitos", &ids)
        .await
        .assert_invalid(&["attachment_ids"]);
    assert_eq!(Message::query().count().await?, 0);
    publish(&app, &world, &world.owner, &world.general, "Dez", &ids[..10])
        .await
        .assert_status(201)
        .assert_json_count_at("message.attachments", 10);
    let linked = Attachment::query()
        .filter(Attachment::message_id.is_not_null())
        .count()
        .await?;
    assert_eq!(linked, 10);

    Ok(())
}

#[laravel::test]
async fn an_attachment_of_another_sender_or_workspace_or_message_is_refused(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    let inside_member = Member::query()
        .filter(Member::user_id.eq(inside.id))
        .first_or_fail()
        .await?;
    let theirs = stored(&world.workspace, &inside_member, "dele.png", PNG, 1.minutes()).await?;
    let elsewhere = {
        let stranger = User::factory().create().await?;
        let other = db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;
        let member = Member::query()
            .filter(Member::workspace_id.eq(other.id))
            .first_or_fail()
            .await?;
        stored(&other, &member, "fora.png", PNG, 1.minutes()).await?
    };
    let used = stored(&world.workspace, &world.member, "usado.png", PNG, 1.minutes()).await?;
    publish(&app, &world, &world.owner, &world.general, "Primeira", &[used.id])
        .await
        .assert_status(201);
    let before = Message::query().count().await?;

    for refused in [&theirs, &elsewhere, &used] {
        publish(&app, &world, &world.owner, &world.general, "Roubo", &[refused.id])
            .await
            .assert_invalid(&["attachment_ids"]);
    }

    assert_eq!(Message::query().count().await?, before);
    assert_eq!(Attachment::find_or_fail(theirs.id).await?.message_id, None);
    assert_eq!(Attachment::find_or_fail(elsewhere.id).await?.message_id, None);

    Ok(())
}

#[laravel::test]
async fn an_orphan_older_than_24_hours_goes_with_its_file(app: Application) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;
    let old = stored(&world.workspace, &world.member, "velho.png", PNG, 25.hours()).await?;
    let fresh = stored(&world.workspace, &world.member, "novo.png", PNG, 23.hours()).await?;
    let linked = stored(&world.workspace, &world.member, "preso.png", PNG, 48.hours()).await?;
    let message = create!(Message {
        channel_id: world.general.id,
        member_id: world.member.id,
        sequence: 1,
        body: "oi",
    })
    .await?;
    link(&linked, &message).await?;

    purge_orphans().await?;
    purge_orphans().await?;

    assert!(Attachment::find(old.id).await?.is_none());
    disk.assert_missing(&old.path).await;
    assert!(Attachment::find(fresh.id).await?.is_some());
    disk.assert_exists(&fresh.path).await;
    assert!(Attachment::find(linked.id).await?.is_some());
    disk.assert_exists(&linked.path).await;
    let _ = app;

    Ok(())
}

#[laravel::test]
async fn a_participant_gets_the_bytes_with_the_safe_headers(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    let picture = stored(&world.workspace, &world.member, "print do erro.png", PNG, 1.minutes()).await?;
    let drawing = stored(
        &world.workspace,
        &world.member,
        "desenho.svg",
        "image/svg+xml",
        1.minutes(),
    )
    .await?;
    let report = stored(
        &world.workspace,
        &world.member,
        "relatório.pdf",
        "application/pdf",
        1.minutes(),
    )
    .await?;
    publish(
        &app,
        &world,
        &world.owner,
        &world.general,
        "Anexos",
        &[picture.id, drawing.id, report.id],
    )
    .await
    .assert_status(201);

    let shown = app.get(access_url(&world.workspace, &picture)).acting_as(&inside).await;
    shown
        .assert_ok()
        .assert_header("content-type", PNG)
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_contains("content-disposition", "inline")
        .assert_header_contains("content-disposition", "print do erro.png");
    assert_eq!(shown.text(), "bytes");
    app.get(access_url(&world.workspace, &drawing))
        .acting_as(&inside)
        .await
        .assert_ok()
        .assert_header("content-type", "image/svg+xml")
        .assert_header("x-content-type-options", "nosniff")
        .assert_header_contains("content-disposition", "attachment");
    app.get(access_url(&world.workspace, &report))
        .acting_as(&inside)
        .await
        .assert_ok()
        .assert_header("content-type", "application/pdf")
        .assert_header_contains("content-disposition", "attachment");

    Ok(())
}

#[laravel::test]
async fn whoever_cannot_read_the_conversation_now_gets_404(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let private = private_channel(&world).await?;
    let (inside, outside) = world.other_members().await?;
    let removed = Member::query()
        .filter(Member::user_id.eq(inside.id))
        .first_or_fail()
        .await?;
    let file = stored(&world.workspace, &world.member, "segredo.png", PNG, 1.minutes()).await?;
    publish(&app, &world, &world.owner, &private, "Só aqui", &[file.id])
        .await
        .assert_status(201);
    let stranger = User::factory().create().await?;
    db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;
    let url = access_url(&world.workspace, &file);

    app.get(&url).acting_as(&world.owner).await.assert_ok();
    app.get(&url).acting_as(&outside).await.assert_not_found();
    app.get(&url).acting_as(&stranger).await.assert_not_found();
    app.get(&url).await.assert_status(302);
    remove_member(&world.owner, &removed).await?;
    app.get(&url).acting_as(&inside).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_removed_member_loses_a_public_attachment_too(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    let member = Member::query()
        .filter(Member::user_id.eq(inside.id))
        .first_or_fail()
        .await?;
    let file = stored(&world.workspace, &world.member, "a.png", PNG, 1.minutes()).await?;
    publish(&app, &world, &world.owner, &world.general, "Oi", &[file.id])
        .await
        .assert_status(201);
    let url = access_url(&world.workspace, &file);
    app.get(&url).acting_as(&inside).await.assert_ok();

    remove_member(&world.owner, &member).await?;

    app.get(&url).acting_as(&inside).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn an_orphan_is_for_its_sender_only(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    let orphan = stored(&world.workspace, &world.member, "rascunho.png", PNG, 1.minutes()).await?;
    let url = access_url(&world.workspace, &orphan);

    app.get(&url).acting_as(&world.owner).await.assert_ok();
    app.get(&url).acting_as(&inside).await.assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_status_command_shows_the_rows_the_orphans_and_the_files_of_the_volume(
    app: Application,
) -> laravel::Result<()> {
    let disk = storage::fake("attachments")?;
    let world = world().await?;
    let linked = stored(&world.workspace, &world.member, "preso.png", PNG, 1.hours()).await?;
    stored(&world.workspace, &world.member, "solto.png", PNG, 1.hours()).await?;
    stored(&world.workspace, &world.member, "solto-2.png", PNG, 1.hours()).await?;
    let message = create!(Message {
        channel_id: world.general.id,
        member_id: world.member.id,
        sequence: 1,
        body: "oi",
    })
    .await?;
    link(&linked, &message).await?;
    disk.put("1/sem-linha", "abc").await?;

    let usage = app::actions::attachments::usage().await?;

    assert_eq!(
        usage,
        app::actions::attachments::Usage {
            rows: 3,
            row_bytes: 15,
            orphans: 2,
            files: 4,
            file_bytes: 18
        }
    );
    let command = app.command("status").await;
    command.assert_successful();
    assert!(command.output().contains("files on disk"));
    assert!(command.output().contains("0.0 MB (18 bytes)"));

    Ok(())
}

#[laravel::test]
async fn the_files_page_lists_the_conversation_and_its_threads_newest_first_for_whoever_reads_it(
    app: Application,
) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    let private = private_channel(&world).await?;
    let (_, outside) = world.other_members().await?;
    let print = stored(&world.workspace, &world.member, "print.png", PNG, 1.minutes()).await?;
    let root = publish(&app, &world, &world.owner, &private, "O print", &[print.id]).await;
    root.assert_status(201);
    let root_id = root.json()["message"]["id"].as_i64().unwrap();
    let report = stored(
        &world.workspace,
        &world.member,
        "relatorio.pdf",
        "application/pdf",
        1.minutes(),
    )
    .await?;
    app.post(format!("{}/messages/{root_id}/replies", world.channel_url(&private)))
        .acting_as(&world.owner)
        .json(json!({ "body": "O relatório", "client_id": laravel::str::uuid(), "attachment_ids": [report.id] }))
        .await
        .assert_status(201);
    let gone = stored(&world.workspace, &world.member, "apagado.png", PNG, 1.minutes()).await?;
    let deleted = publish(&app, &world, &world.owner, &private, "Vai sair", &[gone.id]).await;
    let deleted_id = deleted.json()["message"]["id"].as_i64().unwrap();
    app.delete(format!("{}/messages/{deleted_id}", world.channel_url(&private)))
        .acting_as(&world.owner)
        .await
        .assert_successful();
    let url = upload_url(&world, &private);

    let page = app.get(&url).acting_as(&world.owner).await;

    page.assert_ok();
    let files = page.assert_inertia().prop("files").cloned().expect("files");
    let names: Vec<&str> = files
        .as_array()
        .unwrap()
        .iter()
        .map(|file| file["name"].as_str().unwrap())
        .collect();
    assert_eq!(names, ["relatorio.pdf", "print.png"]);
    assert!(
        files[0]["href"]
            .as_str()
            .unwrap()
            .contains(&format!("?thread={root_id}&message="))
    );
    assert_eq!(files[1]["url"], json!(access_url(&world.workspace, &print)));
    app.get(&url).acting_as(&outside).await.assert_not_found();
    let stranger = User::factory().create().await?;
    let elsewhere = db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;
    let foreign = Channel::find_or_fail(elsewhere.default_channel_id.unwrap()).await?;
    app.get(upload_url(&world, &foreign))
        .acting_as(&world.owner)
        .await
        .assert_not_found();

    Ok(())
}
