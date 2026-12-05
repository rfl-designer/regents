use laravel::db;

/// `Message`s of the `Channel` after the `Member`'s `ReadMarker`, not counting their own.
pub async fn unread_count(member_id: i64, channel_id: i64) -> laravel::Result<i64> {
    let count = db::query!(
        "SELECT count(*) FROM messages
         WHERE channel_id = {channel_id}
           AND member_id <> {member_id}
           AND sequence > coalesce(
               (SELECT last_read_sequence FROM read_markers
                WHERE member_id = {member_id} AND channel_id = {channel_id}),
               0)"
    )
    .scalar::<i64>()
    .await?;

    Ok(count.unwrap_or(0))
}
