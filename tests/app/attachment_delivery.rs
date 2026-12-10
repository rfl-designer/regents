use std::time::Instant;

use app::actions::device_channel::Presence;
use app::models::{Attachment, Channel, ChannelVisibility};
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::db;
use laravel::model::create;
use laravel::storage;
use laravel::testing::prelude::*;
use regents_protocol::channel::{AttachmentRef, DaemonMessage, ServerMessage};
use serde_json::{Value, json};

use crate::support::fake_daemon::FakeDaemon;
use crate::support::world::{World, world};

const CHUNK: usize = 256 * 1024;

/// An `Attachment` of the owner with bytes on the disk, as an upload leaves it.
async fn stored(world: &World, name: &str, content_type: &str, bytes: Vec<u8>) -> laravel::Result<Attachment> {
    let path = format!("{}/{}", world.workspace.id, laravel::str::uuid());
    storage::disk("attachments")?.put(&path, bytes.clone()).await?;

    create!(Attachment {
        workspace_id: world.workspace.id,
        member_id: world.member.id,
        name: name,
        size: i64::try_from(bytes.len()).unwrap_or(i64::MAX),
        content_type: content_type,
        path: path,
    })
    .await
}

async fn say_with(app: &Application, world: &World, channel: &Channel, body: &str, attachments: &[&Attachment]) {
    let ids: Vec<i64> = attachments.iter().map(|attachment| attachment.id).collect();
    app.post(format!("{}/messages", world.channel_url(channel)))
        .acting_as(&world.owner)
        .json(json!({ "body": body, "client_id": laravel::str::uuid(), "attachment_ids": ids }))
        .await
        .assert_status(201);
}

async fn daemon_of(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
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

fn pattern(size: usize) -> Vec<u8> {
    (0..size).map(|at| u8::try_from(at % 251).unwrap_or_default()).collect()
}

/// The `run.start` of the `Run` that a mention opens, with its `Attachment`s and its input.
async fn started(daemon: &mut FakeDaemon) -> (i64, Vec<AttachmentRef>, String) {
    match daemon.recv().await {
        Some(ServerMessage::RunStart {
            run_id,
            attachments,
            input,
            ..
        }) => (run_id, attachments, input),
        other => panic!("expected run.start, got {other:?}"),
    }
}

fn reference(attachment: &Attachment) -> AttachmentRef {
    AttachmentRef {
        id: attachment.id,
        name: attachment.name.clone(),
        size: attachment.size,
        content_type: attachment.content_type.clone(),
    }
}

async fn request(daemon: &FakeDaemon, run_id: i64, attachment: &Attachment) {
    daemon
        .send(DaemonMessage::AttachmentRequest {
            run_id,
            attachment_id: attachment.id,
        })
        .await;
}

/// The chunks of one `Attachment`, until the last: `(index, last, bytes)`.
async fn chunks_of(daemon: &mut FakeDaemon, attachment: &Attachment) -> Vec<(u32, bool, Vec<u8>)> {
    let mut chunks = Vec::new();
    loop {
        match daemon.recv().await {
            Some(ServerMessage::AttachmentChunk {
                attachment_id,
                index,
                last,
                data,
                ..
            }) if attachment_id == attachment.id => {
                chunks.push((index, last, STANDARD.decode(data).expect("base64 chunk")));
                if last {
                    return chunks;
                }
            }
            other => panic!("expected an attachment.chunk, got {other:?}"),
        }
    }
}

#[laravel::test]
async fn run_start_lists_the_attachments_of_the_trigger_and_of_the_delta(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let earlier = stored(&world, "erro.png", "image/png", pattern(10)).await?;
    let trigger = stored(&world, "log.txt", "text/plain", pattern(20)).await?;
    say_with(&app, &world, &world.general, "veja o print", &[&earlier]).await;
    say_with(&app, &world, &world.general, "@revisor e o log?", &[&trigger]).await;

    let (_, attachments, input) = started(&mut daemon).await;

    assert_eq!(attachments, vec![reference(&trigger), reference(&earlier)]);
    assert!(input.contains("Attachments: erro.png (image/png, 10 bytes)"), "{input}");
    assert!(input.contains("Attachments: log.txt (text/plain, 20 bytes)"), "{input}");

    Ok(())
}

#[laravel::test]
async fn the_server_sends_an_attachment_in_chunks_of_256_kib(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let bytes = pattern(2 * CHUNK + 1000);
    let file = stored(&world, "dados.bin", "application/octet-stream", bytes.clone()).await?;
    say_with(&app, &world, &world.general, "@revisor leia", &[&file]).await;
    let (run_id, _, _) = started(&mut daemon).await;

    request(&daemon, run_id, &file).await;
    let chunks = chunks_of(&mut daemon, &file).await;

    let shape: Vec<(u32, bool, usize)> = chunks
        .iter()
        .map(|(index, last, data)| (*index, *last, data.len()))
        .collect();
    assert_eq!(shape, vec![(0, false, CHUNK), (1, false, CHUNK), (2, true, 1000)]);
    let joined: Vec<u8> = chunks.into_iter().flat_map(|(_, _, data)| data).collect();
    assert_eq!(joined, bytes);

    Ok(())
}

#[laravel::test]
async fn an_empty_attachment_arrives_as_one_last_chunk(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let file = stored(&world, "vazio.txt", "text/plain", Vec::new()).await?;
    say_with(&app, &world, &world.general, "@revisor leia", &[&file]).await;
    let (run_id, _, _) = started(&mut daemon).await;

    request(&daemon, run_id, &file).await;

    assert_eq!(chunks_of(&mut daemon, &file).await, vec![(0, true, Vec::new())]);

    Ok(())
}

#[laravel::test]
async fn an_attachment_outside_the_scope_of_the_agent_fails_and_sends_no_bytes(
    app: Application,
) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let own = stored(&world, "meu.txt", "text/plain", pattern(5)).await?;
    say_with(&app, &world, &world.general, "@revisor oi", &[&own]).await;
    let (run_id, _, _) = started(&mut daemon).await;
    let private = private_channel(&world).await?;
    let secret = stored(&world, "segredo.txt", "text/plain", pattern(5)).await?;
    say_with(&app, &world, &private, "só nós", &[&secret]).await;
    let orphan = stored(&world, "solto.txt", "text/plain", pattern(5)).await?;

    for outside in [&secret, &orphan] {
        request(&daemon, run_id, outside).await;
        assert_eq!(
            daemon.recv().await,
            Some(ServerMessage::AttachmentFailed {
                run_id,
                attachment_id: outside.id
            })
        );
    }
    daemon
        .send(DaemonMessage::AttachmentRequest {
            run_id: run_id + 1000,
            attachment_id: own.id,
        })
        .await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::AttachmentFailed {
            run_id: run_id + 1000,
            attachment_id: own.id
        })
    );
    assert_eq!(daemon.recv().await, None, "no chunk follows a failure");

    Ok(())
}

#[laravel::test]
async fn a_25_mb_attachment_goes_through_while_the_channel_keeps_answering(app: Application) -> laravel::Result<()> {
    storage::fake("attachments")?;
    let world = world().await?;
    world.agent("revisor", "/r").await?;
    let mut daemon = daemon_of(&world).await;
    let bytes = pattern(25 * 1024 * 1024);
    let file = stored(&world, "grande.bin", "application/octet-stream", bytes.clone()).await?;
    say_with(&app, &world, &world.general, "@revisor leia", &[&file]).await;
    let (run_id, _, _) = started(&mut daemon).await;

    let began = Instant::now();
    request(&daemon, run_id, &file).await;
    daemon
        .send(DaemonMessage::McpRequest {
            run_id,
            request_id: 1,
            method: "tools/list".to_owned(),
            params: Value::Null,
        })
        .await;
    let (mut received, mut pieces) = (Vec::new(), 0);
    let (mut seen, mut answered_at, mut last_at) = (0, None, None);
    while last_at.is_none() || answered_at.is_none() {
        match daemon.recv().await {
            Some(ServerMessage::AttachmentChunk { index, last, data, .. }) => {
                assert_eq!(index, pieces);
                pieces += 1;
                received.extend(STANDARD.decode(data).expect("base64 chunk"));
                last_at = last.then_some(seen);
            }
            Some(ServerMessage::McpResponse { .. }) => answered_at = Some(seen),
            other => panic!("unexpected {other:?}"),
        }
        seen += 1;
    }

    assert!(received == bytes, "the 25 MB arrive intact");
    assert!(began.elapsed().as_secs() < 20, "took {:?}", began.elapsed());
    assert!(
        answered_at < last_at,
        "the answer of another call went in the middle of the transfer ({answered_at:?} vs {last_at:?})"
    );

    Ok(())
}
