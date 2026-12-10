use std::collections::HashMap;

use laravel::model::model;
use laravel::time::Timestamp;
use serde::Serialize;

/// A file that a `Member` or an `Agent` sends. It has no `message_id` until the sender publishes the `Message`.
#[model]
pub struct Attachment {
    pub id: i64,
    pub workspace_id: i64,
    pub message_id: Option<i64>,
    pub member_id: Option<i64>,
    pub agent_id: Option<i64>,
    /// The name the sender gave the file. Only the database keeps it: the bytes have a random name.
    pub name: String,
    pub size: i64,
    pub content_type: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    /// Where the bytes are on the `attachments` disk.
    pub path: String,
    pub created_at: Timestamp,
}

/// What the UI and the stream show of an `Attachment`.
#[derive(Clone, Debug, Serialize)]
pub struct AttachmentPayload {
    pub id: i64,
    pub name: String,
    pub size: i64,
    pub content_type: String,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub url: String,
}

impl Attachment {
    pub fn payload(&self) -> AttachmentPayload {
        AttachmentPayload {
            id: self.id,
            name: self.name.clone(),
            size: self.size,
            content_type: self.content_type.clone(),
            width: self.width,
            height: self.height,
            url: format!("/workspaces/{}/attachments/{}", self.workspace_id, self.id),
        }
    }
}

impl Attachment {
    /// The payloads of the `Attachment`s of `message_ids`, by `Message`, in order of upload.
    pub async fn payloads_of(message_ids: &[i64]) -> laravel::Result<HashMap<i64, Vec<AttachmentPayload>>> {
        let attachments = Self::query()
            .filter(Self::message_id.is_in(message_ids))
            .order_by(Self::id)
            .get()
            .await?;
        let mut by_message: HashMap<i64, Vec<AttachmentPayload>> = HashMap::new();
        for attachment in attachments {
            if let Some(message_id) = attachment.message_id {
                by_message.entry(message_id).or_default().push(attachment.payload());
            }
        }

        Ok(by_message)
    }
}
