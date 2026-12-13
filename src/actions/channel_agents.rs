use laravel::db;

use crate::actions::routines;
use crate::actions::runs::stop;
use crate::models::{Agent, AgentChannelParticipant, Channel, ConversationKind, Routine, Run, RunStatus};

#[derive(Debug, thiserror::Error)]
pub enum ChannelAgentError {
    #[error("Este Agent está arquivado.")]
    Archived,
    #[error("Este Agent está pausado.")]
    Paused,
    #[error("{}", crate::actions::maestro::STAYS_IN_CHANNELS)]
    Maestro,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for ChannelAgentError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// Shares the `Channel` and then the `Agent`, so a pause that holds the `Agent` waits for this insert and a pause that
/// came first shows in `paused_at`. An `Agent` that is already in the `Channel` stays as it is.
pub async fn add_agent(channel: &Channel, agent: &Agent) -> Result<(), ChannelAgentError> {
    db::transaction(async |tx| {
        Channel::query()
            .filter(Channel::id.eq(channel.id))
            .shared_lock()
            .first_or_fail()
            .await?;
        let locked = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .shared_lock()
            .first_or_fail()
            .await?;
        if locked.is_archived() {
            return Ok(Err(ChannelAgentError::Archived));
        }
        if locked.is_paused() {
            return Ok(Err(ChannelAgentError::Paused));
        }

        let (channel_id, agent_id, now) = (channel.id, agent.id, laravel::now());
        db::query!(
            tx,
            "INSERT INTO agent_channel_participants (channel_id, agent_id, created_at)
             VALUES ({channel_id}, {agent_id}, {now})
             ON CONFLICT (channel_id, agent_id) DO NOTHING"
        )
        .insert()
        .await?;

        Ok(Ok(()))
    })
    .await?
}

/// Takes the `Agent` out of the `Channel` and stops its `Run`s there, in its `Thread`s too. The `Channel` lock makes a concurrent
/// `Message` either queue its `Run` first, and this function stops it, or not mention the `Agent` at all.
/// The `Maestro` never leaves a `Channel`.
pub async fn remove_agent(channel: &Channel, agent: &Agent) -> Result<(), ChannelAgentError> {
    if agent.is_maestro {
        return Err(ChannelAgentError::Maestro);
    }
    db::transaction(async |tx| {
        // The `Routine`s come before the `Channel` in the order of the locks.
        Routine::query()
            .filter(Routine::channel_id.eq(channel.id))
            .order_by(Routine::id)
            .lock_for_update()
            .get()
            .await?;
        Channel::query()
            .filter(Channel::id.eq(channel.id))
            .lock_for_update()
            .first_or_fail()
            .await?;

        AgentChannelParticipant::query()
            .filter(AgentChannelParticipant::channel_id.eq(channel.id) & AgentChannelParticipant::agent_id.eq(agent.id))
            .delete()
            .await?;
        routines::pause_orphans(tx, channel.workspace_id).await?;

        Ok(())
    })
    .await?;

    let mut conversation_ids: Vec<i64> = Channel::query()
        .filter(Channel::root_channel_id.eq(channel.id))
        .get()
        .await?
        .into_iter()
        .map(|thread| thread.id)
        .collect();
    conversation_ids.push(channel.id);
    let runs = Run::query()
        .filter(
            Run::channel_id.is_in(&conversation_ids)
                & Run::agent_id.eq(agent.id)
                & Run::status.is_in([RunStatus::Queued, RunStatus::Running]),
        )
        .order_by(Run::id)
        .get()
        .await?;
    for run in runs {
        stop(&run).await?;
    }

    Ok(())
}

/// The other `Agent`s of a `Channel` that are not archived, by name. A `DirectMessage` has none.
pub(crate) async fn colleagues(root: &Channel, agent_id: i64) -> laravel::Result<Vec<Agent>> {
    if root.kind != ConversationKind::Channel {
        return Ok(Vec::new());
    }
    let ids: Vec<i64> = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(root.id) & AgentChannelParticipant::agent_id.ne(agent_id))
        .get()
        .await?
        .into_iter()
        .map(|participant| participant.agent_id)
        .collect();
    let mut agents = Agent::query()
        .filter(Agent::id.is_in(&ids) & Agent::active())
        .get()
        .await?;
    agents.sort_by(|a, b| a.name.cmp(&b.name));

    Ok(agents)
}

/// What an `Agent` learns about each colleague: never the instructions.
pub(crate) fn colleague_lines(agents: &[Agent]) -> String {
    let lines: Vec<String> = agents
        .iter()
        .map(|agent| {
            let paused = if agent.is_paused() { " (paused)" } else { "" };
            match &agent.description {
                Some(description) => format!("- @{}{paused}: {description}", agent.name),
                None => format!("- @{}{paused}", agent.name),
            }
        })
        .collect();

    lines.join("\n")
}
