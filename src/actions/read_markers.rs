use std::collections::HashMap;

use laravel::db;
use serde::Serialize;

use crate::actions::mentions::mentioned_names;
use crate::events::ReadMarkerUpdated;
use crate::models::{Channel, Member, Message, ReadMarker};

/// `Message`s of the `Channel` after the `Member`'s `ReadMarker`, not counting their own. A `Message` of an `Agent` counts.
pub async fn unread_count(member_id: i64, channel_id: i64) -> laravel::Result<i64> {
    let count = db::query!(
        "SELECT count(*) FROM messages
         WHERE channel_id = {channel_id}
           AND member_id IS DISTINCT FROM {member_id}
           AND sequence > coalesce(
               (SELECT last_read_sequence FROM read_markers
                WHERE member_id = {member_id} AND channel_id = {channel_id}),
               0)"
    )
    .scalar::<i64>()
    .await?;

    Ok(count.unwrap_or(0))
}

#[derive(Clone, Debug, Serialize)]
pub struct ReadMarkerState {
    pub channel_id: i64,
    pub sequence: Option<i64>,
    pub message_id: Option<i64>,
    pub unread_count: i64,
}

/// Moves the `ReadMarker` up to `message`; an older `message` leaves it where it is.
pub async fn advance(member: &Member, channel: &Channel, message: &Message) -> laravel::Result<ReadMarkerState> {
    let (member_id, channel_id, sequence, now) = (member.id, channel.id, message.sequence, laravel::now());

    db::transaction(async |tx| {
        db::query!(
            tx,
            "INSERT INTO read_markers (member_id, channel_id, last_read_sequence, updated_at)
             VALUES ({member_id}, {channel_id}, {sequence}, {now})
             ON CONFLICT (member_id, channel_id) DO UPDATE SET
                 last_read_sequence = greatest(coalesce(read_markers.last_read_sequence, 0), excluded.last_read_sequence),
                 updated_at = excluded.updated_at"
        )
        .insert()
        .await?;

        dispatch_state(tx, member, channel).await
    })
    .await
}

/// Moves the `ReadMarker` to the `Message` before `message`, even backwards; empty before the first one.
pub async fn mark_unread(member: &Member, channel: &Channel, message: &Message) -> laravel::Result<ReadMarkerState> {
    let (member_id, channel_id, now) = (member.id, channel.id, laravel::now());
    let sequence = (message.sequence > 1).then(|| message.sequence - 1);

    db::transaction(async |tx| {
        db::query!(
            tx,
            "INSERT INTO read_markers (member_id, channel_id, last_read_sequence, updated_at)
             VALUES ({member_id}, {channel_id}, {sequence}, {now})
             ON CONFLICT (member_id, channel_id) DO UPDATE SET
                 last_read_sequence = excluded.last_read_sequence,
                 updated_at = excluded.updated_at"
        )
        .insert()
        .await?;

        dispatch_state(tx, member, channel).await
    })
    .await
}

async fn dispatch_state(
    tx: &mut db::AnyTransaction<'_>,
    member: &Member,
    channel: &Channel,
) -> laravel::Result<ReadMarkerState> {
    let sequence = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member.id) & ReadMarker::channel_id.eq(channel.id))
        .first_or_fail()
        .await?
        .last_read_sequence;
    let message_id = match sequence {
        Some(sequence) => Message::query()
            .filter(Message::channel_id.eq(channel.id) & Message::sequence.eq(sequence))
            .first()
            .await?
            .map(|message| message.id),
        None => None,
    };
    let state = ReadMarkerState {
        channel_id: channel.id,
        sequence,
        message_id,
        unread_count: unread_count(member.id, channel.id).await?,
    };

    let event = ReadMarkerUpdated {
        workspace_id: channel.workspace_id,
        user_id: member.user_id,
        channel_id: channel.id,
        kind: channel.kind,
        sequence,
        message_id,
        unread_count: state.unread_count,
    };
    tx.after_commit(|| async move { event.dispatch().await }).await?;

    Ok(state)
}

/// [`unread_count`] of every `Channel` the `Member` participates in, by `Channel` id, in one query.
/// A `Channel` without unread `Message`s is missing from the map.
pub async fn unread_counts(member_id: i64) -> laravel::Result<HashMap<i64, i64>> {
    let counts = db::query!(
        "SELECT messages.channel_id, count(*) FROM messages
         JOIN channel_participants ON channel_participants.channel_id = messages.channel_id
             AND channel_participants.member_id = {member_id}
         LEFT JOIN read_markers ON read_markers.channel_id = messages.channel_id
             AND read_markers.member_id = {member_id}
         WHERE messages.member_id IS DISTINCT FROM {member_id}
           AND messages.sequence > coalesce(read_markers.last_read_sequence, 0)
         GROUP BY messages.channel_id"
    )
    .select_as::<(i64, i64)>()
    .await?;

    Ok(counts.into_iter().collect())
}

/// Of the unread `Message`s that [`unread_counts`] counts, how many mention `handle`, by `Channel` id. A `Channel`
/// without a mention is missing from the map.
pub async fn mention_counts(member_id: i64, handle: &str) -> laravel::Result<HashMap<i64, i64>> {
    let unread = db::query!(
        "SELECT messages.channel_id, messages.body FROM messages
         JOIN channel_participants ON channel_participants.channel_id = messages.channel_id
             AND channel_participants.member_id = {member_id}
         LEFT JOIN read_markers ON read_markers.channel_id = messages.channel_id
             AND read_markers.member_id = {member_id}
         WHERE messages.member_id IS DISTINCT FROM {member_id}
           AND messages.sequence > coalesce(read_markers.last_read_sequence, 0)
           AND messages.body LIKE '%@%'"
    )
    .select_as::<(i64, String)>()
    .await?;
    let mut counts = HashMap::new();
    for (channel_id, body) in unread {
        if mentioned_names(&body).iter().any(|name| name == handle) {
            *counts.entry(channel_id).or_insert(0) += 1;
        }
    }

    Ok(counts)
}

/// The unread `Message`s that mention `handle`, oldest first, by conversation id: unlike [`mention_counts`] it also reads
/// the `Thread`s, whose `Channel` takes its participants from the root. A conversation without a mention is missing.
pub async fn unread_mentions(member_id: i64, handle: &str) -> laravel::Result<HashMap<i64, Vec<i64>>> {
    let unread = db::query!(
        "SELECT messages.channel_id, messages.id, messages.body FROM messages
         JOIN channels ON channels.id = messages.channel_id
         JOIN channel_participants ON channel_participants.channel_id = coalesce(channels.root_channel_id, channels.id)
             AND channel_participants.member_id = {member_id}
         LEFT JOIN read_markers ON read_markers.channel_id = messages.channel_id
             AND read_markers.member_id = {member_id}
         WHERE messages.member_id IS DISTINCT FROM {member_id}
           AND messages.sequence > coalesce(read_markers.last_read_sequence, 0)
           AND messages.body LIKE '%@%'
         ORDER BY messages.id"
    )
    .select_as::<(i64, i64, String)>()
    .await?;
    let mut mentions: HashMap<i64, Vec<i64>> = HashMap::new();
    for (channel_id, message_id, body) in unread {
        if mentioned_names(&body).iter().any(|name| name == handle) {
            mentions.entry(channel_id).or_default().push(message_id);
        }
    }

    Ok(mentions)
}
