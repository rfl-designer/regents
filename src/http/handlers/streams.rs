use laravel::container::Inject;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::task;

use crate::http::current_member::CurrentMember;
use crate::services::workspace_stream::WorkspaceStream;

pub async fn show(current: CurrentMember, stream: Inject<WorkspaceStream>) -> EventStream {
    let mut connection = stream.connect(current.workspace.id, current.user.id);

    // The hub drops the connection right after `membership.changed`, which ends this loop.
    EventStream::channel(async move |sse| {
        loop {
            match task::timeout(15.seconds(), connection.receiver.recv()).await {
                Ok(Some(envelope)) => sse.send(Event::new(envelope.kind, Json(envelope.data))).await?,
                Ok(None) => return Ok(()),
                // Only a failed send shows that the client left; the page ignores `ping`.
                Err(_) => sse.send(Event::new("ping", "")).await?,
            }
        }
    })
}
