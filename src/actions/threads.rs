use std::collections::HashMap;

use laravel::db::{self, AnyTransaction};
use laravel::prelude::*;

use crate::models::{Author, Channel, Member, Message, ThreadSummary};

const AUTHORS_SHOWN: usize = 5;

/// The `Thread` of `parent`, created by the first call. The unique `parent_message_id` makes two calls at once return the
/// same row, even without the lock of the root. The caller holds the lock of `root`.
pub(crate) async fn find_or_create(
    tx: &mut AnyTransaction<'_>,
    root: &Channel,
    parent: &Message,
) -> laravel::Result<Channel> {
    let (name, workspace_id, root_id, parent_id, now) = (
        format!("thread:{}", parent.id),
        root.workspace_id,
        root.id,
        parent.id,
        laravel::now(),
    );
    db::query!(
        tx,
        "INSERT INTO channels (workspace_id, name, visibility, kind, root_channel_id, parent_message_id, created_at, updated_at)
         VALUES ({workspace_id}, {name}, 'private', 'thread', {root_id}, {parent_id}, {now}, {now})
         ON CONFLICT DO NOTHING"
    )
    .insert()
    .await?;

    Channel::query()
        .filter(Channel::parent_message_id.eq(parent.id))
        .first_or_fail()
        .await
}

/// The summary of one `Thread`, without the unread count of any viewer.
pub async fn summary(thread: &Channel) -> laravel::Result<ThreadSummary> {
    let parent_id = thread.parent_message_id.or_abort(500)?;

    summaries_of(&[parent_id], None).await?.remove(&parent_id).or_abort(500)
}

/// The summaries of the `Thread`s of `parent_ids`, by parent `Message` id. `unread_count` is the viewer's, and only for
/// the `Thread`s where they have a `ReadMarker`; a marker without a sequence counts every reply of the others.
pub async fn summaries(parent_ids: &[i64], viewer: &Member) -> laravel::Result<HashMap<i64, ThreadSummary>> {
    summaries_of(parent_ids, Some(viewer)).await
}

async fn summaries_of(parent_ids: &[i64], viewer: Option<&Member>) -> laravel::Result<HashMap<i64, ThreadSummary>> {
    if parent_ids.is_empty() {
        return Ok(HashMap::new());
    }
    let threads = Channel::query()
        .filter(Channel::parent_message_id.is_in(parent_ids))
        .get()
        .await?;
    let thread_ids: Vec<i64> = threads.iter().map(|thread| thread.id).collect();
    if thread_ids.is_empty() {
        return Ok(HashMap::new());
    }

    let counts: HashMap<i64, (i64, i64)> = db::query!(
        "SELECT channel_id, count(*), max(id) FROM messages WHERE channel_id IN ({...thread_ids}) GROUP BY channel_id"
    )
    .select_as::<(i64, i64, i64)>()
    .await?
    .into_iter()
    .map(|(channel_id, count, last_id)| (channel_id, (count, last_id)))
    .collect();
    let latest_by_author = db::query!(
        "SELECT channel_id, max(id) FROM messages WHERE channel_id IN ({...thread_ids})
         GROUP BY channel_id, member_id, agent_id"
    )
    .select_as::<(i64, i64)>()
    .await?;
    let mut recent: HashMap<i64, Vec<i64>> = HashMap::new();
    for (channel_id, message_id) in latest_by_author {
        recent.entry(channel_id).or_default().push(message_id);
    }
    for ids in recent.values_mut() {
        ids.sort_unstable_by(|a, b| b.cmp(a));
        ids.truncate(AUTHORS_SHOWN);
    }

    let wanted: Vec<i64> = recent.values().flatten().copied().collect();
    let messages: HashMap<i64, Message> = Message::query()
        .with((Message::member.with(Member::user), Message::agent))
        .filter(Message::id.is_in(&wanted))
        .get()
        .await?
        .into_iter()
        .map(|message| (message.id, message))
        .collect();
    let unread = unread_counts(&thread_ids, viewer).await?;

    Ok(threads
        .into_iter()
        .filter_map(|thread| {
            let (reply_count, last_id) = counts.get(&thread.id).copied()?;
            let last_reply = messages.get(&last_id)?;
            let authors = recent[&thread.id]
                .iter()
                .filter_map(|id| messages.get(id).map(Author::of))
                .collect();

            Some((
                thread.parent_message_id?,
                ThreadSummary {
                    id: thread.id,
                    parent_message_id: thread.parent_message_id?,
                    reply_count,
                    last_reply_at: last_reply.created_at,
                    authors,
                    unread_count: unread.get(&thread.id).copied(),
                },
            ))
        })
        .collect())
}

/// The replies of the others after the marker of `viewer`, by `Thread` id, for the `Thread`s where the viewer has a marker.
async fn unread_counts(thread_ids: &[i64], viewer: Option<&Member>) -> laravel::Result<HashMap<i64, i64>> {
    let Some(viewer) = viewer else {
        return Ok(HashMap::new());
    };
    let member_id = viewer.id;
    let counts = db::query!(
        "SELECT read_markers.channel_id, count(messages.id) FROM read_markers
         LEFT JOIN messages ON messages.channel_id = read_markers.channel_id
             AND messages.member_id IS DISTINCT FROM {member_id}
             AND messages.sequence > coalesce(read_markers.last_read_sequence, 0)
         WHERE read_markers.member_id = {member_id} AND read_markers.channel_id IN ({...thread_ids})
         GROUP BY read_markers.channel_id"
    )
    .select_as::<(i64, i64)>()
    .await?;

    Ok(counts.into_iter().collect())
}
