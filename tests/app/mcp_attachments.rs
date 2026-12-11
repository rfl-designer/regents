use app::actions::device_channel::Presence;
use app::models::{Agent, Attachment, Channel, ChannelVisibility, Message, Run};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::db;
use laravel::model::{create, update};
use laravel::storage;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{Part, RunEvent, ToolState};
use serde_json::{Value, json};

use crate::support::fake_daemon::FakeDaemon;
use crate::support::world::{World, world};

const PIECE: usize = 256 * 1024;
const LIMIT: usize = 25 * 1024 * 1024;

struct Live {
    world: World,
    daemon: FakeDaemon,
    agent: Agent,
    run: Run,
    next: u64,
}

/// A `Run` of `revisor` in `general`, started by a mention.
async fn live(app: &Application) -> laravel::Result<Live> {
    storage::fake("attachments")?;
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world.say(app, &world.general, "@revisor olhe").await.assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let run = Run::find_or_fail(run_id).await?;

    Ok(Live {
        world,
        daemon,
        agent,
        run,
        next: 0,
    })
}

impl Live {
    async fn call(&mut self, tool: &str, arguments: Value) -> Value {
        self.next += 1;
        self.daemon
            .send(DaemonMessage::McpRequest {
                run_id: self.run.id,
                request_id: self.next,
                method: "tools/call".to_owned(),
                params: json!({ "name": tool, "arguments": arguments }),
            })
            .await;
        loop {
            match self.daemon.recv().await {
                Some(ServerMessage::McpResponse { result, .. }) => return result,
                Some(_) => {}
                None => panic!("no mcp.response"),
            }
        }
    }

    /// Sends `bytes` as the daemon does and returns the answer of the server.
    async fn upload(&mut self, upload_id: u64, name: &str, bytes: &[u8]) -> ServerMessage {
        let pieces: Vec<&[u8]> = match bytes.is_empty() {
            true => vec![&[]],
            false => bytes.chunks(PIECE).collect(),
        };
        let count = pieces.len();
        for (index, piece) in pieces.into_iter().enumerate() {
            self.piece(
                upload_id,
                name,
                u32::try_from(index).unwrap(),
                index + 1 == count,
                piece,
            )
            .await;
        }

        self.reply().await
    }

    async fn piece(&self, upload_id: u64, name: &str, index: u32, last: bool, bytes: &[u8]) {
        self.daemon
            .send(DaemonMessage::AttachmentUpload {
                run_id: self.run.id,
                upload_id,
                name: name.to_owned(),
                index,
                last,
                data: STANDARD.encode(bytes),
            })
            .await;
    }

    async fn reply(&mut self) -> ServerMessage {
        self.daemon.recv().await.expect("an answer to the upload")
    }

    /// The id of the orphan `Attachment` that the server made for an upload.
    async fn stored(&mut self, upload_id: u64, name: &str, bytes: &[u8]) -> i64 {
        match self.upload(upload_id, name, bytes).await {
            ServerMessage::AttachmentStored { attachment_id, .. } => attachment_id,
            other => panic!("expected attachment.stored, got {other:?}"),
        }
    }
}

fn text(result: &Value) -> &str {
    result["content"][0]["text"].as_str().unwrap()
}

/// An `Attachment` of the owner in `channel`, with bytes on the disk, in a `Message` the owner sent.
async fn shared(
    app: &Application,
    world: &World,
    channel: &Channel,
    name: &str,
    bytes: &[u8],
) -> laravel::Result<Attachment> {
    let path = format!("{}/{}", world.workspace.id, laravel::str::uuid());
    storage::disk("attachments")?.put(&path, bytes.to_vec()).await?;
    let attachment = create!(Attachment {
        workspace_id: world.workspace.id,
        member_id: world.member.id,
        name: name,
        size: i64::try_from(bytes.len()).unwrap(),
        content_type: "image/png",
        path: path,
    })
    .await?;
    app.post(format!("{}/messages", world.channel_url(channel)))
        .acting_as(&world.owner)
        .json(json!({ "body": "veja", "client_id": laravel::str::uuid(), "attachment_ids": [attachment.id] }))
        .await
        .assert_status(201);

    Attachment::find_or_fail(attachment.id).await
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

async fn posted_by(agent: &Agent, body: &str) -> laravel::Result<Vec<Message>> {
    Message::query()
        .filter(Message::agent_id.eq(agent.id) & Message::body.eq(body))
        .get()
        .await
}

#[laravel::test]
async fn read_messages_shows_only_the_metadata_of_the_files(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let file = shared(
        &app,
        &live.world,
        &live.world.general,
        "erro\n503.png",
        b"SEGREDO-DOS-BYTES",
    )
    .await?;

    let read = live.call("read_messages", json!({})).await;

    let text = text(&read);
    assert!(
        text.contains(&format!(
            "attachments: [id {} · erro 503.png · 17 bytes · image/png]",
            file.id
        )),
        "{text}"
    );
    assert!(!text.contains("SEGREDO"), "no bytes: {text}");
    assert!(!text.contains(&file.path), "no path on the volume: {text}");
    assert!(!text.contains("/attachments"), "{text}");

    Ok(())
}

#[laravel::test]
async fn read_messages_gives_the_current_text_and_omits_the_deleted(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let world = &live.world;
    let url = |id: i64| format!("{}/messages/{id}", world.channel_url(&world.general));
    let mut ids = Vec::new();
    for body in ["texto antigo", "texto que some"] {
        let response = world.say(&app, &world.general, body).await;
        response.assert_status(201);
        ids.push(response.json()["message"]["id"].as_i64().expect("an id"));
    }
    app.patch(url(ids[0]))
        .acting_as(&world.owner)
        .json(json!({ "body": "texto novo" }))
        .await
        .assert_status(200);
    app.delete(url(ids[1])).acting_as(&world.owner).await.assert_status(200);

    let read = live.call("read_messages", json!({})).await;

    let text = text(&read);
    assert!(text.contains("texto novo"), "{text}");
    assert!(
        text.contains(" -03:00] "),
        "the hour of the Workspace, with its offset: {text}"
    );
    assert!(
        !text.contains("texto antigo") && !text.contains("texto que some"),
        "{text}"
    );
    assert!(
        !text.contains(&format!("[id {} ", ids[1])),
        "no marker for the deleted: {text}"
    );

    Ok(())
}

impl Live {
    /// Sends a `Run` event and waits for its `ack`.
    async fn event(&mut self, sequence: i64, event: RunEvent) {
        self.daemon
            .send(DaemonMessage::Event {
                run_id: self.run.id,
                sequence,
                event,
            })
            .await;
        loop {
            match self.daemon.recv().await {
                Some(ServerMessage::Ack { sequence: acked, .. }) if acked == sequence => return,
                Some(_) => {}
                None => panic!("no ack of {sequence}"),
            }
        }
    }
}

fn read_tool(index: u32, output: &str) -> RunEvent {
    RunEvent::PartClosed {
        index,
        part: Part::Tool {
            name: "mcp__regents__read_messages".to_owned(),
            input: json!({}),
            state: ToolState::Completed,
            output: Some(output.to_owned()),
        },
    }
}

async fn parts_text(run: &Run) -> laravel::Result<String> {
    Ok(serde_json::to_string(&Run::find_or_fail(run.id).await?.parts.0).expect("the parts serialize"))
}

#[laravel::test]
async fn the_details_of_a_run_that_read_a_message_lose_its_text_when_it_is_deleted_or_edited(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let channel_url = live.world.channel_url(&live.world.general);
    let url = |id: i64| format!("{channel_url}/messages/{id}");
    let mut ids = Vec::new();
    for body in [
        "a senha é chave-secreta-77\nlinha dois da senha",
        "texto que muda",
        "o vizinho fica",
    ] {
        let response = live.world.say(&app, &live.world.general, body).await;
        response.assert_status(201);
        ids.push(response.json()["message"]["id"].as_i64().expect("an id"));
    }
    let read = text(&live.call("read_messages", json!({})).await).to_owned();
    assert!(
        read.contains("chave-secreta-77") && read.contains("texto que muda"),
        "{read}"
    );
    live.event(
        1,
        RunEvent::Started {
            native_session_id: "sessao".to_owned(),
        },
    )
    .await;
    live.event(2, read_tool(0, &read)).await;
    assert!(parts_text(&live.run).await?.contains("chave-secreta-77"));

    app.delete(url(ids[0]))
        .acting_as(&live.world.owner)
        .await
        .assert_status(200);
    app.patch(url(ids[1]))
        .acting_as(&live.world.owner)
        .json(json!({ "body": "texto novo" }))
        .await
        .assert_status(200);

    let saved = parts_text(&live.run).await?;
    assert!(
        !saved.contains("chave-secreta-77") && !saved.contains("linha dois"),
        "{saved}"
    );
    assert!(!saved.contains("texto que muda"), "{saved}");
    assert!(
        saved.contains(&format!("[id {}", ids[0])) && saved.contains("(message deleted)"),
        "{saved}"
    );
    assert!(saved.contains("o vizinho fica"), "{saved}");
    // The projection in memory still holds the read; the next save must not write it back.
    live.event(3, read_tool(1, &read)).await;
    let saved = parts_text(&live.run).await?;
    assert!(
        !saved.contains("chave-secreta-77") && !saved.contains("linha dois"),
        "{saved}"
    );
    assert!(saved.contains("o vizinho fica"), "{saved}");
    let found = db::query!("SELECT count(*) FROM runs WHERE strpos(parts::text, 'chave-secreta-77') > 0")
        .scalar::<i64>()
        .await?;
    assert_eq!(found, Some(0));

    Ok(())
}

#[laravel::test]
async fn deleting_the_reply_of_an_agent_leaves_no_text_in_its_run(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let said = |index: u32, text: &str| RunEvent::PartClosed {
        index,
        part: Part::Text { text: text.to_owned() },
    };
    live.event(
        1,
        RunEvent::Started {
            native_session_id: "sessao".to_owned(),
        },
    )
    .await;
    live.event(2, said(0, "a imagem diz segredo-azul-41")).await;
    assert!(parts_text(&live.run).await?.contains("segredo-azul-41"));

    let reply = format!(
        "{}/messages/{}",
        live.world.channel_url(&live.world.general),
        live.run.message_id
    );
    app.delete(&reply).acting_as(&live.world.owner).await.assert_status(200);
    assert!(!parts_text(&live.run).await?.contains("segredo-azul-41"));

    // The `Run` goes on: what it says after the delete is not kept either.
    live.event(3, said(1, "e mais segredo-azul-41")).await;
    live.event(
        4,
        RunEvent::Finished {
            result: regents_protocol::run::FinishResult::Completed,
            exit_code: Some(0),
            error: None,
            tokens: regents_protocol::run::Tokens {
                input: 0,
                cache_write: 0,
                cache_read: 0,
                output: 0,
            },
            stderr: None,
        },
    )
    .await;
    let found = db::query!(
        "SELECT (SELECT count(*) FROM runs WHERE strpos(parts::text, 'segredo-azul-41') > 0)
              + (SELECT count(*) FROM messages WHERE strpos(body, 'segredo-azul-41') > 0)"
    )
    .scalar::<i64>()
    .await?;
    assert_eq!(found, Some(0));

    Ok(())
}

#[laravel::test]
async fn fetch_attachment_names_the_file_for_the_daemon_inside_the_scope_and_refuses_outside_it(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let inside = shared(&app, &live.world, &live.world.general, "ok.png", b"dentro").await?;
    let private = private_channel(&live.world).await?;
    let secret = shared(&app, &live.world, &private, "segredo.png", b"fora").await?;
    let orphan = {
        let path = format!("{}/solto", live.world.workspace.id);
        storage::disk("attachments")?.put(&path, b"solto".to_vec()).await?;
        create!(Attachment {
            workspace_id: live.world.workspace.id,
            member_id: live.world.member.id,
            name: "solto.png",
            size: 5,
            content_type: "image/png",
            path: path,
        })
        .await?
    };

    let found = live.call("fetch_attachment", json!({ "id": inside.id })).await;
    assert_eq!(found["isError"], Value::Null);
    assert_eq!(
        found["attachment"],
        json!({ "id": inside.id, "name": "ok.png", "size": 6, "content_type": "image/png" })
    );

    for id in [
        json!(secret.id),
        json!(orphan.id),
        json!(inside.id + 9999),
        json!("x"),
        Value::Null,
    ] {
        let refused = live.call("fetch_attachment", json!({ "id": id })).await;
        assert_eq!(refused["isError"], true, "{id}");
        assert_eq!(refused["attachment"], Value::Null, "no file named for the daemon: {id}");
        assert!(!text(&refused).contains("segredo.png"), "{}", text(&refused));
    }

    Ok(())
}

#[laravel::test]
async fn a_file_of_another_workspace_is_out_of_scope(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let other = world().await?;
    let foreign = shared(&app, &other, &other.general, "alheio.png", b"x").await?;

    let refused = live.call("fetch_attachment", json!({ "id": foreign.id })).await;

    assert_eq!(refused["isError"], true);
    assert_eq!(refused["attachment"], Value::Null);

    Ok(())
}

#[laravel::test]
async fn an_uploaded_file_posts_with_the_message_of_the_agent(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let bytes: Vec<u8> = (0..(PIECE + 1000)).map(|at| u8::try_from(at % 251).unwrap()).collect();
    let first = live.stored(1, "dados.bin", &bytes).await;
    let second = live.stored(2, "../../nota.txt", b"oi").await;

    let posted = live
        .call(
            "post_message",
            json!({ "text": "segue", "attachment_ids": [first, second] }),
        )
        .await;

    assert_eq!(posted["isError"], Value::Null, "{posted}");
    let message = posted_by(&live.agent, "segue")
        .await?
        .pop()
        .expect("the message of the agent");
    let files = Attachment::query()
        .filter(Attachment::message_id.eq(message.id))
        .order_by(Attachment::id)
        .get()
        .await?;
    assert_eq!(files.len(), 2);
    assert_eq!(
        (files[0].id, files[0].name.as_str(), files[0].size),
        (first, "dados.bin", i64::try_from(bytes.len()).unwrap())
    );
    assert_eq!((files[1].id, files[1].name.as_str()), (second, "nota.txt"));
    for file in &files {
        assert_eq!(file.agent_id, Some(live.agent.id));
        assert_eq!(file.member_id, None);
        assert_eq!(file.workspace_id, live.world.workspace.id);
        assert_eq!(file.content_type, "application/octet-stream");
    }
    let stored = storage::disk("attachments")?
        .get_with_limit(&files[0].path, 1 << 20)
        .await?;
    assert!(stored.as_ref() == bytes.as_slice(), "the bytes arrive intact");

    Ok(())
}

#[laravel::test]
async fn an_image_upload_is_typed_by_its_bytes_and_not_by_its_name(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let png = STANDARD
        .decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mP8z8BQDwAEhQGAhKmMIQAAAABJRU5ErkJggg==")
        .unwrap();

    let id = live.stored(1, "print.txt", &png).await;
    let script = live.stored(2, "foto.png", b"<script>alert(1)</script>").await;

    let png = Attachment::find_or_fail(id).await?;
    assert_eq!(
        (png.content_type.as_str(), png.width, png.height),
        ("image/png", Some(1), Some(1))
    );
    assert_eq!(
        Attachment::find_or_fail(script).await?.content_type,
        "application/octet-stream"
    );

    Ok(())
}

#[laravel::test]
async fn an_upload_over_25_mb_out_of_order_or_of_a_dead_run_is_refused_and_leaves_nothing(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;

    let too_big = live.upload(1, "grande.bin", &vec![7; LIMIT + 1]).await;
    assert!(
        matches!(too_big, ServerMessage::UploadFailed { upload_id: 1, .. }),
        "{too_big:?}"
    );

    live.piece(2, "a.txt", 0, false, b"a").await;
    live.piece(2, "a.txt", 2, true, b"b").await;
    assert!(matches!(
        live.reply().await,
        ServerMessage::UploadFailed { upload_id: 2, .. }
    ));

    live.piece(3, "a.txt", 1, true, b"a").await;
    assert!(
        matches!(live.reply().await, ServerMessage::UploadFailed { upload_id: 3, .. }),
        "no first piece"
    );

    let exact = live.upload(4, "limite.bin", &vec![7; LIMIT]).await;
    assert!(
        matches!(exact, ServerMessage::AttachmentStored { .. }),
        "25 MB go through: {exact:?}"
    );

    update!(live.run { stopping: true }).await?;
    let dead = live.upload(5, "tarde.txt", b"x").await;
    assert!(
        matches!(dead, ServerMessage::UploadFailed { upload_id: 5, .. }),
        "{dead:?}"
    );

    let names: Vec<String> = Attachment::query()
        .get()
        .await?
        .into_iter()
        .map(|file| file.name)
        .collect();
    assert_eq!(names, vec!["limite.bin".to_owned()]);

    Ok(())
}

#[laravel::test]
async fn a_post_takes_only_the_unclaimed_uploads_of_this_agent_and_at_most_ten(
    app: Application,
) -> laravel::Result<()> {
    let mut live = live(&app).await?;
    let own = live.stored(1, "meu.txt", b"meu").await;
    let other = live.world.agent("vizinho", "/v").await?;
    let foreign = {
        let path = format!("{}/vizinho", live.world.workspace.id);
        storage::disk("attachments")?.put(&path, b"v".to_vec()).await?;
        create!(Attachment {
            workspace_id: live.world.workspace.id,
            agent_id: other.id,
            name: "dele.txt",
            size: 1,
            content_type: "text/plain",
            path: path,
        })
        .await?
    };
    let member_upload = {
        let path = format!("{}/membro", live.world.workspace.id);
        storage::disk("attachments")?.put(&path, b"m".to_vec()).await?;
        create!(Attachment {
            workspace_id: live.world.workspace.id,
            member_id: live.world.member.id,
            name: "da-ana.txt",
            size: 1,
            content_type: "text/plain",
            path: path,
        })
        .await?
    };
    let many: Vec<i64> = (1..=11).collect();

    for ids in [
        json!([foreign.id]),
        json!([member_upload.id]),
        json!([own, foreign.id]),
        json!([own, own]),
        json!(many),
        json!(["x"]),
    ] {
        let refused = live
            .call("post_message", json!({ "text": "negado", "attachment_ids": ids }))
            .await;
        assert_eq!(refused["isError"], true, "{ids}");
    }
    assert!(posted_by(&live.agent, "negado").await?.is_empty(), "nothing was posted");
    assert_eq!(
        Attachment::find_or_fail(own).await?.message_id,
        None,
        "the upload stays free after a refusal"
    );

    let posted = live
        .call("post_message", json!({ "text": "bom", "attachment_ids": [own] }))
        .await;
    assert_eq!(posted["isError"], Value::Null);
    let again = live
        .call(
            "post_message",
            json!({ "text": "bom de novo", "attachment_ids": [own] }),
        )
        .await;
    assert_eq!(again["isError"], true, "a file goes to one message only");
    assert_eq!(posted_by(&live.agent, "bom").await?.len(), 1);
    assert!(posted_by(&live.agent, "bom de novo").await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_path_that_reaches_the_server_posts_nothing(app: Application) -> laravel::Result<()> {
    let mut live = live(&app).await?;

    for paths in [json!(["~/.ssh/id_rsa"]), json!(["/etc/passwd", "../x"])] {
        let refused = live
            .call("post_message", json!({ "text": "caminho", "attachments": paths }))
            .await;
        assert_eq!(refused["isError"], true);
    }

    assert!(posted_by(&live.agent, "caminho").await?.is_empty());
    assert_eq!(Attachment::query().count().await?, 0);

    Ok(())
}
