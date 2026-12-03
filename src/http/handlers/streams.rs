use laravel::container::Inject;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;

use crate::http::current_member::CurrentMember;
use crate::services::workspace_stream::WorkspaceStream;

pub async fn show(current: CurrentMember, stream: Inject<WorkspaceStream>) -> EventStream {
    let mut connection = stream.connect(current.workspace.id, current.user.id);

    // The hub drops the connection right after `membership.changed`, which ends this loop.
    EventStream::channel(async move |sse| {
        while let Some(envelope) = connection.receiver.recv().await {
            sse.send(Event::new(envelope.kind, Json(envelope.data))).await?;
        }

        Ok(())
    })
}
