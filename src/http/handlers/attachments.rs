use laravel::http::UploadedFile;
use laravel::prelude::*;
use laravel::storage::FileResponse;
use serde_json::json;

use crate::actions::attachments;
use crate::http::current_member::CurrentMember;
use crate::models::{Attachment, Message};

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
            current.participates(message.channel_id).await?
        }
        None => attachment.member_id == Some(current.member.id),
    };
    laravel::abort_unless(readable, 404)?;

    attachments::file_response(&attachment).await
}
