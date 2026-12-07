use std::collections::HashMap;

use laravel::db;

use crate::models::{Agent, Channel, ChannelParticipant, ConversationKind, Member};

pub enum DirectTarget {
    Member(Member),
    Agent(Agent),
}

/// The `DirectMessage` between `opener` and the target, created on the first call. Two calls at once, from either side,
/// return the same row: the unique `direct_key` decides which insert wins. The insert names no conflict target, because
/// the `name` derived from the key is unique too, and a concurrent insert can hit that index first.
pub async fn open_direct_message(opener: &Member, target: DirectTarget) -> laravel::Result<Channel> {
    let (key, direct_agent_id, member_ids) = match &target {
        DirectTarget::Member(other) => {
            let (low, high) = (opener.id.min(other.id), opener.id.max(other.id));
            (format!("m:{low}:{high}"), None, vec![low, high])
        }
        DirectTarget::Agent(agent) => (format!("a:{}:{}", opener.id, agent.id), Some(agent.id), vec![opener.id]),
    };
    let (name, workspace_id, now) = (format!("dm:{key}"), opener.workspace_id, laravel::now());

    db::transaction(async |tx| {
        db::query!(
            tx,
            "INSERT INTO channels (workspace_id, name, visibility, kind, direct_key, direct_agent_id, created_at, updated_at)
             VALUES ({workspace_id}, {name}, 'private', 'direct', {key}, {direct_agent_id}, {now}, {now})
             ON CONFLICT DO NOTHING"
        )
        .insert()
        .await?;
        let direct = Channel::query()
            .filter(Channel::direct_key.eq(key.as_str()))
            .first_or_fail()
            .await?;
        let channel_id = direct.id;

        for member_id in member_ids {
            db::query!(
                tx,
                "INSERT INTO channel_participants (channel_id, member_id, created_at)
                 VALUES ({channel_id}, {member_id}, {now})
                 ON CONFLICT (channel_id, member_id) DO NOTHING"
            )
            .insert()
            .await?;
        }
        if let Some(agent_id) = direct_agent_id {
            db::query!(
                tx,
                "INSERT INTO agent_channel_participants (channel_id, agent_id, created_at)
                 VALUES ({channel_id}, {agent_id}, {now})
                 ON CONFLICT (channel_id, agent_id) DO NOTHING"
            )
            .insert()
            .await?;
        }

        Ok(direct)
    })
    .await
}

/// The `DirectMessage` of `member` with each `Agent`, by `Agent` id. It exists from the opening, with or without a `Message`.
pub async fn agent_directs(member: &Member) -> laravel::Result<HashMap<i64, i64>> {
    let directs = Channel::query()
        .has_where(Channel::participants, ChannelParticipant::member_id.eq(member.id))
        .filter(Channel::kind.eq(ConversationKind::Direct) & Channel::direct_agent_id.is_not_null())
        .get()
        .await?;

    Ok(directs
        .into_iter()
        .filter_map(|direct| Some((direct.direct_agent_id?, direct.id)))
        .collect())
}
