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

    Ok(())
}
