use laravel::container::Inject;
use laravel::event::{Event, listener};
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::events::{
    AgentUpdated, ApprovalUpdated, BoardUpdated, DeviceUpdated, ExampleEvent, MembershipChanged, MessageCreated,
    MessageUpdated, ReadMarkerUpdated, RunUpdated, SessionReset, ThreadUpdated, WikiUpdated,
};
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
async fn stream_message_updated(event: Event<MessageUpdated>, stream: Inject<WorkspaceStream>) {
    publish(
        &stream,
        event.workspace_id,
        "message.updated",
        json!(event.payload),
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_board_updated(event: Event<BoardUpdated>, stream: Inject<WorkspaceStream>) {
    publish(
        &stream,
        event.workspace_id,
        "board.updated",
        json!({ "channel_id": event.channel_id }),
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_thread_updated(event: Event<ThreadUpdated>, stream: Inject<WorkspaceStream>) {
    publish(
        &stream,
        event.workspace_id,
        "thread.updated",
        json!(event.payload),
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_read_marker_updated(event: Event<ReadMarkerUpdated>, stream: Inject<WorkspaceStream>) {
    let data = json!({
        "channel_id": event.channel_id,
        "kind": event.kind,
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
async fn stream_session_reset(event: Event<SessionReset>, stream: Inject<WorkspaceStream>) {
    let data = json!({
        "agent_id": event.agent_id,
        "conversation_id": event.conversation_id,
        "member_name": event.member_name,
        "at": event.at,
    });
    publish(
        &stream,
        event.workspace_id,
        "session.reset",
        data,
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_wiki_updated(event: Event<WikiUpdated>, stream: Inject<WorkspaceStream>) {
    let data = json!({
        "id": event.page_id,
        "channel_id": event.channel_id,
        "title": event.title,
        "summary": event.summary,
        "revision": event.revision,
        "deleted": event.deleted,
    });
    publish(
        &stream,
        event.workspace_id,
        "wiki.updated",
        data,
        event.recipient_user_ids.clone(),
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

#[listener]
async fn stream_device_updated(event: Event<DeviceUpdated>, stream: Inject<WorkspaceStream>) {
    let data = json!({ "id": event.device_id, "state": event.state, "outdated": event.outdated });
    for (workspace_id, user_ids) in &event.recipients {
        publish(&stream, *workspace_id, "device.updated", data.clone(), user_ids.clone()).await;
    }
}

#[listener]
async fn stream_agent_updated(event: Event<AgentUpdated>, stream: Inject<WorkspaceStream>) {
    let data = json!({ "id": event.agent_id, "name": event.name, "kit": event.kit, "paused": event.paused, "activity": event.activity });
    publish(
        &stream,
        event.workspace_id,
        "agent.updated",
        data,
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_run_updated(event: Event<RunUpdated>, stream: Inject<WorkspaceStream>) {
    publish(
        &stream,
        event.workspace_id,
        "run.updated",
        json!(event.payload),
        event.recipient_user_ids.clone(),
    )
    .await;
}

#[listener]
async fn stream_approval_updated(event: Event<ApprovalUpdated>, stream: Inject<WorkspaceStream>) {
    for (user_ids, payload) in &event.groups {
        publish(
            &stream,
            event.workspace_id,
            "approval.updated",
            json!(payload),
            user_ids.clone(),
        )
        .await;
    }
}

async fn publish(stream: &WorkspaceStream, workspace_id: i64, kind: &str, data: Value, user_ids: Vec<i64>) {
    let envelope = StreamEnvelope {
        workspace_id,
        kind: kind.to_owned(),
        data,
        user_ids,
        open_channel_id: None,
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
