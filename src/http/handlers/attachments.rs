use std::collections::HashMap;

use laravel::db;
use laravel::http::UploadedFile;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::storage::FileResponse;
use laravel::time::Timestamp;
use serde::Serialize;
use serde_json::json;

use crate::actions::attachments;
use crate::features::Features;
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{Attachment, AttachmentPayload, Author, Channel, Member, Message, Routine};

// shortcut: the page lists the newest 200 files; add pages when a conversation holds more.
const LISTED: i64 = 200;

#[derive(Serialize)]
struct ListedFile {
    #[serde(flatten)]
    attachment: AttachmentPayload,
    author: Author,
    created_at: Timestamp,
    /// The `Message` that holds the file, in its context.
    href: String,
}

/// The "Arquivos" page: the files of a conversation and of its `Thread`s, newest first, for whoever reads it now.
pub async fn index(current: CurrentMember, Params((_, channel_id)): Params<(i64, i64)>) -> laravel::Result<Page> {
    laravel::abort_unless(laravel::config().section::<Features>().channel_files, 404)?;
    let channel = current.reading_channel(channel_id).await?;
    laravel::abort_unless(channel.root_channel_id.is_none(), 404)?;

    let ids: Vec<i64> = db::query!(
        "SELECT a.id FROM attachments a
         JOIN messages m ON m.id = a.message_id
         JOIN channels c ON c.id = m.channel_id
         WHERE coalesce(c.root_channel_id, c.id) = {channel_id} AND m.deleted_at IS NULL
         ORDER BY a.id DESC
         LIMIT {LISTED}"
    )
    .select_as::<(i64,)>()
    .await?
    .into_iter()
    .map(|(id,)| id)
    .collect();
    let attachments = Attachment::query()
        .filter(Attachment::id.is_in(&ids))
        .order_by(Attachment::id)
        .get()
        .await?;
    let message_ids: Vec<i64> = attachments
        .iter()
        .filter_map(|attachment| attachment.message_id)
        .collect();
    let messages: HashMap<i64, Message> = Message::query()
        .with((
            Message::member.with(Member::user),
            Message::agent,
            Message::routine.with(Routine::creator.with(Member::user)),
        ))
        .filter(Message::id.is_in(&message_ids))
        .get()
        .await?
        .into_iter()
        .map(|message| (message.id, message))
        .collect();
    let conversation_ids: Vec<i64> = messages.values().map(|message| message.channel_id).collect();
    let conversations: HashMap<i64, Channel> = Channel::query()
        .filter(Channel::id.is_in(&conversation_ids))
        .get()
        .await?
        .into_iter()
        .map(|conversation| (conversation.id, conversation))
        .collect();

    let mut files = Vec::with_capacity(attachments.len());
    for attachment in attachments.iter().rev() {
        let Some(message) = attachment.message_id.and_then(|id| messages.get(&id)) else {
            continue;
        };
        files.push(ListedFile {
            attachment: attachment.payload(),
            author: Author::of(message),
            created_at: message.created_at,
            href: conversations[&message.channel_id].message_href(message.id).await?,
        });
    }

    Ok(inertia::render(
        "channels/Files",
        props! {
            shell => shell_props(&current).await?,
            channel => json!({
                "id": channel.id,
                "name": channel.name,
                "kind": channel.kind,
                "visibility": channel.visibility,
            }),
            files => files,
        },
    ))
}

#[laravel::input]
#[validate(authenticated)]
pub struct StoreAttachment {
    #[validate(
        required.message("Escolha um arquivo."),
        max_kilobytes(25_600).message("O arquivo tem no máximo 25 MB.")
    )]
    pub file: UploadedFile,
}

/// An upload before the `Message`: the sender sees it, and nobody else until it is published.
pub async fn store(
    current: CurrentMember,
    Params((_, channel_id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreAttachment>,
) -> laravel::Result<Response> {
    current.participating_channel(channel_id).await?;
    let attachment = attachments::store(&current.member, &form.file).await?;

    Ok((StatusCode::CREATED, Json(json!({ "attachment": attachment.payload() }))).into_response())
}

/// The bytes, for whoever reads the conversation of the `Message` now. Anyone else gets a 404, as if it did not exist.
pub async fn show(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<FileResponse> {
    let attachment = Attachment::query()
        .filter(Attachment::id.eq(id) & Attachment::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)?;
    let readable = match attachment.message_id {
        Some(message_id) => {
            let message = Message::find(message_id).await?.or_abort(404)?;
            current.reads(message.channel_id).await?
        }
        None => attachment.member_id == Some(current.member.id),
    };
    laravel::abort_unless(readable, 404)?;

    attachments::file_response(&attachment).await
}
