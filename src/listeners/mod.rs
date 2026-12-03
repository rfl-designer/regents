use laravel::container::Inject;
use laravel::event::{Event, listener};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::{MembershipChanged, MessageCreated, ReadMarkerUpdated};
use crate::services::workspace_stream::{StreamEnvelope, WorkspaceStream};

#[listener]
async fn stream_message_created(event: Event<MessageCreated>, stream: Inject<WorkspaceStream>) {
    let data = json!(event.payload);
    publish(
        &stream,
        event.workspace_id,
        "message.created",
        data,
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_read_marker_updated(event: Event<ReadMarkerUpdated>, stream: Inject<WorkspaceStream>) {
    let data = json!({
        "channel_id": event.channel_id,
        "sequence": event.sequence,
        "message_id": event.message_id,
        "unread_count": event.unread_count,
    });
    publish(
        &stream,
        event.workspace_id,
        "read_marker.updated",
        data,
        vec![event.user_id],
    )
    .await;
}

#[listener]
async fn stream_membership_changed(event: Event<MembershipChanged>, stream: Inject<WorkspaceStream>) {
    publish(
        &stream,
        event.workspace_id,
        "membership.changed",
        json!({}),
        vec![event.user_id],
    )
    .await;
}

async fn publish(stream: &WorkspaceStream, workspace_id: i64, kind: &str, data: Value, user_ids: Vec<i64>) {
    let envelope = StreamEnvelope {
        workspace_id,
        kind: kind.to_owned(),
        data,
        user_ids,
    };
    // The change is already committed; the other tabs reload it when their stream reconnects.
    // The limit keeps a Redis that doesn't answer from holding the request that committed it.
    match laravel::task::timeout(300.milliseconds(), stream.publish(&envelope)).await {
        Ok(Ok(())) => {}
        Ok(Err(error)) | Err(error) => tracing::error!(%error, kind, "couldn't publish to the Workspace stream"),
    }
}
