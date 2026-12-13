use std::collections::HashMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use laravel::http::UploadedFile;
use laravel::model::{create, update};
use laravel::storage::{self, Disk};
use laravel::time::ToSpan;

use regents_protocol::channel::ServerMessage;
use tokio::sync::mpsc;

use crate::actions::mcp_gateway::{Origin, live_run};
use crate::actions::mcp_tools;
use crate::models::{Agent, Attachment, Member, Message, Run};

/// The largest file of an upload (the validation says 25 600 KB).
const MAX_BYTES: u64 = 25 * 1024 * 1024;
/// The most files of a `Message`.
pub const MAX_PER_MESSAGE: usize = 10;
/// The size of the pieces that go to a daemon, before base64.
const CHUNK: usize = 256 * 1024;
/// The files a daemon may be sending at once. Each one waits in memory until its last piece.
const OPEN_UPLOADS: usize = 4;

/// The disk of `ATTACHMENTS_PATH`.
const DISK: &str = "attachments";

/// Only these open in the page. An SVG runs script, so it downloads like any other type.
const INLINE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/gif", "image/webp"];

fn disk() -> laravel::Result<Disk> {
    storage::disk(DISK)
}

/// Keeps `file` on the volume under a random name and records it as an orphan of `member`, until a `Message` takes it.
pub async fn store(member: &Member, file: &UploadedFile) -> laravel::Result<Attachment> {
    let content_type = file
        .content_type()
        .or_else(|| {
            file.client_content_type()
                .filter(|claimed| !INLINE_TYPES.contains(claimed))
        })
        .unwrap_or("application/octet-stream")
        .to_owned();
    let size = i64::try_from(file.size()).unwrap_or(i64::MAX);
    let (width, height) = match INLINE_TYPES.contains(&content_type.as_str()) {
        true => imagesize::size(file.path())
            .map(|image| (i32::try_from(image.width).ok(), i32::try_from(image.height).ok()))
            .unwrap_or_default(),
        false => (None, None),
    };
    let name = file.client_name().rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = name.chars().take(255).collect();
    let path = file
        .store_as(member.workspace_id.to_string(), laravel::str::uuid().to_string())
        .disk(DISK)
        .await?;

    let created = create!(Attachment {
        workspace_id: member.workspace_id,
        member_id: member.id,
        name: name,
        size: size,
        content_type: content_type,
        width: width,
        height: height,
        path: path.clone(),
    })
    .await;
    if created.is_err() {
        // The row is the only way to find the file: without it the bytes are garbage.
        disk()?.delete(&path).await?;
    }

    created
}

/// The orphans of `member` named by `ids`, locked, in the order of `ids`. `None` when one is missing, belongs to
/// someone else, is in another `Workspace` or already has a `Message`.
pub async fn claim(member: &Member, ids: &[i64]) -> laravel::Result<Option<Vec<Attachment>>> {
    claim_of(member.workspace_id, Sender::Member(member.id), ids).await
}

/// The same for the uploads of an `Agent`: at most [`MAX_PER_MESSAGE`], and `None` for more.
pub async fn claim_for_agent(agent: &Agent, ids: &[i64]) -> laravel::Result<Option<Vec<Attachment>>> {
    if ids.len() > MAX_PER_MESSAGE {
        return Ok(None);
    }

    claim_of(agent.workspace_id, Sender::Agent(agent.id), ids).await
}

enum Sender {
    Member(i64),
    Agent(i64),
}

async fn claim_of(workspace_id: i64, sender: Sender, ids: &[i64]) -> laravel::Result<Option<Vec<Attachment>>> {
    if ids.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let sender = match sender {
        Sender::Member(id) => Attachment::member_id.eq(id),
        Sender::Agent(id) => Attachment::agent_id.eq(id),
    };
    let found = Attachment::query()
        .filter(
            Attachment::id.is_in(ids)
                & Attachment::workspace_id.eq(workspace_id)
                & sender
                & Attachment::message_id.is_null(),
        )
        .order_by(Attachment::id)
        .lock_for_update()
        .get()
        .await?;
    let mut ordered = Vec::with_capacity(ids.len());
    for id in ids {
        match found.iter().find(|attachment| attachment.id == *id) {
            Some(attachment) => ordered.push(attachment.clone()),
            None => return Ok(None),
        }
    }

    Ok(Some(ordered))
}

pub async fn link(message: &mut Message, attachments: &mut [Attachment]) -> laravel::Result<()> {
    for attachment in attachments.iter_mut() {
        update!(attachment { message_id: message.id }).await?;
    }
    let names = attachments
        .iter()
        .map(|attachment| attachment.name.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    update!(message { file_names: names }).await?;

    Ok(())
}

/// Deletes the rows of the `Attachment`s of a deleted `Message` and returns where their bytes are. The caller deletes
/// the bytes with [`discard`] after the commit, so a rollback never loses a file whose row stays.
pub(crate) async fn detach(message_id: i64) -> laravel::Result<Vec<String>> {
    let files = Attachment::query()
        .filter(Attachment::message_id.eq(message_id))
        .get()
        .await?;
    Attachment::query()
        .filter(Attachment::message_id.eq(message_id))
        .delete()
        .await?;

    Ok(files.into_iter().map(|file| file.path).collect())
}

/// Deletes these files from the volume. A file that is already gone is not an error.
pub(crate) async fn discard(paths: Vec<String>) {
    for path in paths {
        let deleted = match disk() {
            Ok(disk) => disk.delete(&path).await,
            Err(error) => Err(error),
        };
        if let Err(error) = deleted {
            tracing::error!(%error, path, "couldn't delete the file of a deleted Message");
        }
    }
}

/// The tick that deletes the orphans of more than 24 hours: the row first, so no `Message` can claim it while the file goes.
pub async fn purge_orphans() -> laravel::Result<()> {
    let cutoff = laravel::now().timestamp() - 24.hours();
    let orphans = Attachment::query()
        .filter(Attachment::message_id.is_null() & Attachment::created_at.lt(cutoff))
        .order_by(Attachment::id)
        .limit(200)
        .get()
        .await?;
    for orphan in orphans {
        let deleted = Attachment::query()
            .filter(Attachment::id.eq(orphan.id) & Attachment::message_id.is_null())
            .delete()
            .await?;
        if deleted > 0
            && let Err(error) = disk()?.delete(&orphan.path).await
        {
            tracing::error!(%error, path = orphan.path, "couldn't delete the file of an orphan Attachment");
        }
    }

    Ok(())
}

pub fn opens_inline(attachment: &Attachment) -> bool {
    INLINE_TYPES.contains(&attachment.content_type.as_str())
}

pub async fn file_response(attachment: &Attachment) -> laravel::Result<storage::FileResponse> {
    let disk = disk()?;
    let response = match opens_inline(attachment) {
        true => disk.response(&attachment.path)?,
        false => disk.download(&attachment.path)?,
    };

    Ok(response
        .name(attachment.name.clone())
        .content_type(attachment.content_type.clone()))
}

/// Sends `attachment_id` to the daemon of `origin` in `attachment.chunk` messages, or one `attachment.failed` when the
/// `Run` may not read it (it lives in a conversation where the `Agent` of the `Run` is not) or its bytes are gone.
/// Each piece waits for room in `outgoing` and then yields, so the other messages of the connection go in between.
pub async fn deliver(
    origin: Origin,
    run_id: i64,
    attachment_id: i64,
    outgoing: mpsc::Sender<ServerMessage>,
) -> laravel::Result<()> {
    let failed = ServerMessage::AttachmentFailed { run_id, attachment_id };
    let Some(attachment) = readable(origin, run_id, attachment_id).await? else {
        let _ = outgoing.send(failed).await;

        return Ok(());
    };
    let bytes = match disk()?.get_with_limit(&attachment.path, MAX_BYTES).await {
        Ok(bytes) => bytes,
        Err(error) => {
            tracing::error!(%error, attachment_id, "couldn't read the file of an Attachment");
            let _ = outgoing.send(failed).await;

            return Ok(());
        }
    };
    let mut pieces: Vec<&[u8]> = bytes.chunks(CHUNK).collect();
    if pieces.is_empty() {
        pieces.push(&[]);
    }
    let count = pieces.len();
    for (index, piece) in pieces.into_iter().enumerate() {
        let chunk = ServerMessage::AttachmentChunk {
            run_id,
            attachment_id,
            index: u32::try_from(index).unwrap_or(u32::MAX),
            last: index + 1 == count,
            data: STANDARD.encode(piece),
        };
        if outgoing.send(chunk).await.is_err() {
            break;
        }
        tokio::task::yield_now().await;
    }

    Ok(())
}

/// The `Attachment` when it belongs to a `Message` of a conversation of the `Agent` of a live `Run` of this `Device`
/// (ADR 0008).
async fn readable(origin: Origin, run_id: i64, attachment_id: i64) -> laravel::Result<Option<Attachment>> {
    let Some((run, agent)) = live_run(origin, run_id).await? else {
        return Ok(None);
    };

    in_scope(&run, &agent, attachment_id).await
}

/// The `Attachment` when it belongs to a `Message` of a conversation the `Run` reads: where the `Agent` is (ADR 0008),
/// or the reach of the origin `Member` for the `Maestro` (Spec 4.3).
pub(crate) async fn in_scope(run: &Run, agent: &Agent, attachment_id: i64) -> laravel::Result<Option<Attachment>> {
    let Some(attachment) = Attachment::query()
        .filter(Attachment::id.eq(attachment_id) & Attachment::workspace_id.eq(agent.workspace_id))
        .first()
        .await?
    else {
        return Ok(None);
    };
    let Some(message) = Message::find(attachment.message_id.unwrap_or_default()).await? else {
        return Ok(None);
    };

    Ok(mcp_tools::reads(run, agent, message.channel_id)
        .await?
        .then_some(attachment))
}

/// What the CLI sees of an `Attachment`: id, name, size and type. Never the bytes or the path on the volume.
pub fn describe(attachment: &Attachment) -> String {
    let name: String = attachment
        .name
        .chars()
        .map(|letter| if letter.is_control() { ' ' } else { letter })
        .collect();

    format!(
        "id {} · {name} · {} bytes · {}",
        attachment.id, attachment.size, attachment.content_type
    )
}

/// The `describe` text of the `Attachment`s of each `Message` of `message_ids`, in order of upload.
pub async fn described(message_ids: &[i64]) -> laravel::Result<HashMap<i64, String>> {
    let attachments = Attachment::query()
        .filter(Attachment::message_id.is_in(message_ids))
        .order_by(Attachment::id)
        .get()
        .await?;
    let mut by_message: HashMap<i64, Vec<String>> = HashMap::new();
    for attachment in &attachments {
        if let Some(message_id) = attachment.message_id {
            by_message.entry(message_id).or_default().push(describe(attachment));
        }
    }

    Ok(by_message
        .into_iter()
        .map(|(message_id, lines)| (message_id, format!("attachments: [{}]", lines.join("] ["))))
        .collect())
}

/// A piece of a file that a daemon uploads: `attachment.upload`.
pub struct UploadPiece {
    pub run_id: i64,
    pub upload_id: u64,
    pub name: String,
    pub index: u32,
    pub last: bool,
    pub data: String,
}

struct Upload {
    name: String,
    next: u32,
    bytes: Vec<u8>,
}

/// The files that one connection is uploading, by `Run` and upload id. The connection ends, they go.
#[derive(Default)]
pub struct Uploads(HashMap<(i64, u64), Upload>);

/// Takes one piece of an upload. The last piece stores the file as an orphan `Attachment` of the `Agent` of the `Run`
/// and answers `attachment.stored`; a piece that cannot go on answers `attachment.upload_failed`. The size is checked
/// here again: the daemon is not trusted.
pub async fn receive(origin: Origin, uploads: &mut Uploads, piece: UploadPiece) -> Option<ServerMessage> {
    let UploadPiece {
        run_id,
        upload_id,
        name,
        index,
        last,
        data,
    } = piece;
    let key = (run_id, upload_id);
    let failed = |reason: &str| {
        Some(ServerMessage::UploadFailed {
            run_id,
            upload_id,
            reason: reason.to_owned(),
        })
    };
    if index == 0 {
        if uploads.0.len() >= OPEN_UPLOADS && !uploads.0.contains_key(&key) {
            return failed("Too many files are going up at once.");
        }
        match live_run(origin, run_id).await {
            Ok(Some(_)) => {}
            Ok(None) => return failed("This Run can no longer post files."),
            Err(error) => {
                tracing::error!(%error, run_id, "couldn't check the Run of an upload");

                return failed("Regents could not store the file.");
            }
        }
        uploads.0.insert(
            key,
            Upload {
                name,
                next: 0,
                bytes: Vec::new(),
            },
        );
    }
    let Some(upload) = uploads.0.get_mut(&key) else {
        return failed("The upload did not start.");
    };
    let decoded = STANDARD.decode(data);
    let reason = match &decoded {
        _ if index != upload.next => Some("A piece came out of order."),
        Err(_) => Some("A piece is not base64."),
        Ok(bytes) if (upload.bytes.len() + bytes.len()) as u64 > MAX_BYTES => Some("The file is over 25 MB."),
        Ok(_) => None,
    };
    if let Some(reason) = reason {
        uploads.0.remove(&key);

        return failed(reason);
    }
    upload.bytes.extend(decoded.unwrap_or_default());
    upload.next += 1;
    if !last {
        return None;
    }

    let upload = uploads.0.remove(&key)?;
    match store_upload(origin, run_id, upload).await {
        Ok(Some(attachment)) => Some(ServerMessage::AttachmentStored {
            run_id,
            upload_id,
            attachment_id: attachment.id,
        }),
        Ok(None) => failed("This Run can no longer post files."),
        Err(error) => {
            tracing::error!(%error, run_id, "couldn't store an uploaded file");

            failed("Regents could not store the file.")
        }
    }
}

/// Keeps the bytes under a random name and records them as an orphan `Attachment` of the `Agent`, until its
/// `post_message` takes it.
async fn store_upload(origin: Origin, run_id: i64, upload: Upload) -> laravel::Result<Option<Attachment>> {
    let Some((_, agent)) = live_run(origin, run_id).await? else {
        return Ok(None);
    };
    let (content_type, width, height) = sniff(&upload.bytes);
    let name = upload.name.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = match name.is_empty() {
        true => "file".to_owned(),
        false => name.chars().take(255).collect(),
    };
    let size = i64::try_from(upload.bytes.len()).unwrap_or(i64::MAX);
    let path = format!("{}/{}", agent.workspace_id, laravel::str::uuid());
    disk()?.put(&path, upload.bytes).await?;

    let created = create!(Attachment {
        workspace_id: agent.workspace_id,
        agent_id: agent.id,
        name: name,
        size: size,
        content_type: content_type,
        width: width,
        height: height,
        path: path.clone(),
    })
    .await;
    if created.is_err() {
        disk()?.delete(&path).await?;
    }

    created.map(Some)
}

/// The type of an image from its first bytes (the name the sender gave proves nothing) and its size. Other files
/// are `application/octet-stream`: they download.
fn sniff(bytes: &[u8]) -> (&'static str, Option<i32>, Option<i32>) {
    use imagesize::ImageType;

    let content_type = match imagesize::image_type(bytes) {
        Ok(ImageType::Png) => "image/png",
        Ok(ImageType::Jpeg) => "image/jpeg",
        Ok(ImageType::Gif) => "image/gif",
        Ok(ImageType::Webp) => "image/webp",
        _ => return ("application/octet-stream", None, None),
    };
    let (width, height) = imagesize::blob_size(bytes)
        .map(|image| (i32::try_from(image.width).ok(), i32::try_from(image.height).ok()))
        .unwrap_or_default();

    (content_type, width, height)
}

/// What the volume of `Attachment`s holds: the rows, the orphans among them, and the files on the disk.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Usage {
    pub rows: u64,
    pub row_bytes: u64,
    pub orphans: u64,
    pub files: u64,
    pub file_bytes: u64,
}

pub async fn usage() -> laravel::Result<Usage> {
    use laravel::stream::TryStreamExt;

    let mut usage = Usage::default();
    for attachment in Attachment::query().get().await? {
        usage.rows += 1;
        usage.row_bytes += u64::try_from(attachment.size).unwrap_or_default();
        usage.orphans += u64::from(attachment.message_id.is_none());
    }
    let disk = disk()?;
    let paths: Vec<String> = disk.all_files("").try_collect().await?;
    for path in paths {
        usage.files += 1;
        usage.file_bytes += disk.size(&path).await?;
    }

    Ok(usage)
}
