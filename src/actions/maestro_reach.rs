//! What the `Maestro` reads and where it acts in a `Run` (Spec 4.3, ADR 0016): the reach of the origin `Member`, never
//! the reach of the `Maestro` itself, which is in every `Channel`.

use crate::actions::run_origin;
use crate::actions::search::Reader;
use crate::actions::wiki;
use crate::models::{Agent, Channel, ChannelParticipant, ChannelVisibility, ConversationKind, Run};

/// The root conversations of a `Run` of the `Maestro`, by id.
#[derive(Clone, Debug)]
pub struct MaestroReach {
    /// The public `Channel`s of the `Workspace`, the private ones of the origin `Member` and its `DirectMessage` with the
    /// `Maestro`. With no origin `Member`, only the conversation of the `Run`.
    pub read: Vec<i64>,
    /// The `Channel`s of the origin `Member` and its `DirectMessage` with the `Maestro`. With no origin `Member`, only the
    /// conversation of the `Run`.
    pub participate: Vec<i64>,
    pub workspace_id: i64,
    /// The `Maestro`, for `from:me` in a search.
    pub agent_id: i64,
}

/// The reach of the `Run` when its `Agent` is the `Maestro`. `None` for every other `Agent`: it reads as before.
pub async fn reach_of(run: &Run, agent: &Agent) -> laravel::Result<Option<MaestroReach>> {
    if !agent.is_maestro {
        return Ok(None);
    }
    let root_id = Channel::find_or_fail(run.channel_id).await?.root_id();
    let Some(member) = run_origin::origin_member(run).await? else {
        return Ok(Some(MaestroReach {
            read: vec![root_id],
            participate: vec![root_id],
            workspace_id: agent.workspace_id,
            agent_id: agent.id,
        }));
    };
    let joined: Vec<i64> = ChannelParticipant::query()
        .filter(ChannelParticipant::member_id.eq(member.id))
        .get()
        .await?
        .into_iter()
        .map(|participant| participant.channel_id)
        .collect();
    let channels = Channel::query()
        .filter(Channel::workspace_id.eq(agent.workspace_id) & Channel::kind.eq(ConversationKind::Channel))
        .order_by(Channel::id)
        .get()
        .await?;
    let (mut read, mut participate) = (Vec::new(), Vec::new());
    for channel in channels {
        let inside = joined.contains(&channel.id);
        if inside || channel.visibility == ChannelVisibility::Public {
            read.push(channel.id);
        }
        if inside {
            participate.push(channel.id);
        }
    }
    let key = format!("a:{}:{}", member.id, agent.id);
    if let Some(direct) = Channel::query()
        .filter(Channel::direct_key.eq(key.as_str()))
        .first()
        .await?
    {
        read.push(direct.id);
        participate.push(direct.id);
    }

    Ok(Some(MaestroReach {
        read,
        participate,
        workspace_id: agent.workspace_id,
        agent_id: agent.id,
    }))
}

impl MaestroReach {
    /// `true` when `channel_id`, or the conversation that holds it, is in `read`.
    pub async fn reads(&self, channel_id: i64) -> laravel::Result<bool> {
        Ok(self.read.contains(&root_of(channel_id).await?))
    }

    /// `true` when `channel_id`, or the conversation that holds it, is in `participate`.
    pub async fn participates(&self, channel_id: i64) -> laravel::Result<bool> {
        Ok(self.participate.contains(&root_of(channel_id).await?))
    }

    /// The `Workspace` and the `Channel`s of `read`, for the `Wiki`.
    pub async fn wiki_reach(&self) -> laravel::Result<wiki::Reach> {
        let mut channel_ids: Vec<i64> = Channel::query()
            .filter(Channel::id.is_in(&self.read) & Channel::kind.eq(ConversationKind::Channel))
            .get()
            .await?
            .into_iter()
            .map(|channel| channel.id)
            .collect();
        channel_ids.sort_unstable();

        Ok(wiki::Reach {
            workspace_id: self.workspace_id,
            channel_ids,
        })
    }

    pub fn search_reader(&self) -> Reader<'_> {
        Reader::Reach(self)
    }
}

async fn root_of(channel_id: i64) -> laravel::Result<i64> {
    Ok(Channel::find_or_fail(channel_id).await?.root_id())
}
