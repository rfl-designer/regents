use laravel::db;

use crate::models::{Agent, Channel, Member};

pub enum DirectTarget {
    Member(Member),
    Agent(Agent),
}

/// The `DirectMessage` between `opener` and the target, created on the first call. Two calls at once, from either side,
/// return the same row: the unique `direct_key` decides which insert wins. The insert names no conflict target, because
/// the `name` derived from the key is unique too, and a concurrent insert can hit that index first.
pub async fn open_direct_message(opener: &Member, target: DirectTarget) -> laravel::Result<Channel> {
    let DirectTarget::Member(other) = target else {
        unreachable!("the DirectMessage with an Agent arrives with the Agent target");
    };
    let (low, high) = (opener.id.min(other.id), opener.id.max(other.id));
    let key = format!("m:{low}:{high}");
    let (name, workspace_id, now) = (format!("dm:{key}"), opener.workspace_id, laravel::now());

    db::transaction(async |tx| {
        db::query!(
            tx,
            "INSERT INTO channels (workspace_id, name, visibility, kind, direct_key, created_at, updated_at)
             VALUES ({workspace_id}, {name}, 'private', 'direct', {key}, {now}, {now})
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await?;
        let direct = Channel::query()
            .filter(Channel::direct_key.eq(key.as_str()))
            .first_or_fail()
            .await?;

        for member_id in [low, high] {
            let channel_id = direct.id;
            db::query!(
                tx,
                "INSERT INTO channel_participants (channel_id, member_id, created_at)
                 VALUES ({channel_id}, {member_id}, {now})
                 ON CONFLICT (channel_id, member_id) DO NOTHING"
            )
            .insert()
            .await?;
        }

        Ok(direct)
    })
    .await
}
