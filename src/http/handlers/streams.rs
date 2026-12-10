use laravel::container::Inject;
use laravel::http::sse::{Event, EventStream};
use laravel::prelude::*;
use laravel::task;

use crate::http::current_member::CurrentMember;
use crate::services::workspace_stream::WorkspaceStream;

#[laravel::query]
pub struct StreamQuery {
    pub channel: Option<i64>,
    pub thread: Option<i64>,
}

pub async fn show(
    current: CurrentMember,
    Query(query): Query<StreamQuery>,
    stream: Inject<WorkspaceStream>,
) -> laravel::Result<EventStream> {
    let open_channel_ids = current.open_channel_ids(query.channel, query.thread).await?;
    let locale = current.user.language();
    let mut connection = stream.connect(current.workspace.id, current.user.id, open_channel_ids);

    // The hub drops the connection right after `membership.changed`, which ends this loop.
    Ok(EventStream::channel(async move |sse| {
        loop {
            match task::timeout(15.seconds(), connection.receiver.recv()).await {
                Ok(Some(mut envelope)) => {
                    envelope.localize(locale);
                    sse.send(Event::new(envelope.kind, Json(envelope.data))).await?
                }
                Ok(None) => return Ok(()),
                // Only a failed send shows that the client left; the page ignores `ping`.
                Err(_) => sse.send(Event::new("ping", "")).await?,
            }
        }
    }))
}
