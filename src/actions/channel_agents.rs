use laravel::db;

use crate::models::{Agent, AgentChannelParticipant, Channel};

#[derive(Debug, thiserror::Error)]
pub enum ChannelAgentError {
    #[error("Este Agent está pausado.")]
    Paused,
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

pub async fn remove_agent(channel: &Channel, agent: &Agent) -> laravel::Result<()> {
    AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel.id) & AgentChannelParticipant::agent_id.eq(agent.id))
        .delete()
        .await?;

    Ok(())
}
