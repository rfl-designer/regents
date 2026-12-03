use laravel::db::{self, AnyTransaction};

use crate::models::{Channel, Member};

pub async fn join_channel(tx: &mut AnyTransaction<'_>, member: &Member, channel: &Channel) -> laravel::Result<()> {
    let (channel_id, member_id, now) = (channel.id, member.id, laravel::now());

    db::query!(
        tx,
        "INSERT INTO channel_participants (channel_id, member_id, created_at)
         VALUES ({channel_id}, {member_id}, {now})
         ON CONFLICT (channel_id, member_id) DO NOTHING"
    )
    .insert()
    .await?;

    // A newcomer starts with the history read, at the newest `Message` (none yet: null).
    db::query!(
        tx,
        "INSERT INTO read_markers (member_id, channel_id, last_read_sequence, updated_at)
         SELECT {member_id}, id, nullif(last_sequence, 0), {now} FROM channels WHERE id = {channel_id}
         ON CONFLICT (member_id, channel_id) DO NOTHING"
    )
    .insert()
    .await?;

    Ok(())
}
