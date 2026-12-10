use laravel::http::UploadedFile;
use laravel::model::{create, update};
use laravel::storage::{self, Disk};
use laravel::time::ToSpan;

use crate::models::{Attachment, Member, Message};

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
    if ids.is_empty() {
        return Ok(Some(Vec::new()));
    }
    let found = Attachment::query()
        .filter(
            Attachment::id.is_in(ids)
                & Attachment::workspace_id.eq(member.workspace_id)
                & Attachment::member_id.eq(member.id)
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

pub async fn link(message: &Message, attachments: &mut [Attachment]) -> laravel::Result<()> {
    for attachment in attachments {
        update!(attachment { message_id: message.id }).await?;
    }

    Ok(())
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
