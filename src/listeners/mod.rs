use laravel::container::Inject;
use laravel::event::{Event, listener};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::{ExampleEvent, MembershipChanged, MessageCreated, ReadMarkerUpdated};
use crate::services::workspace_stream::{StreamEnvelope, WorkspaceStream};

#[listener]
pub async fn handle_example(event: Event<ExampleEvent>) {
    tracing::info!(id = event.id, "Example event received");
}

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
    let stream = stream.clone();
    let publishing = laravel::task::spawn(async move {
        if let Err(error) = stream.publish(&envelope).await {
            tracing::error!(%error, kind = envelope.kind, "couldn't publish to the Workspace stream");
        }
    });
    // The change is already committed; the other tabs reload it when their stream reconnects.
    // The limit keeps a Redis that doesn't answer from holding the request. It only stops the wait: a cancelled
    // publish would hide Redis's own timeout from the framework, which then never replaces the connection.
    let _ = laravel::task::timeout(300.milliseconds(), publishing).await;
}
