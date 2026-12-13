use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::channel_agents::{ChannelAgentError, add_agent, remove_agent};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::models::ConversationKind;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreChannelAgent {
    pub agent_id: i64,
}

pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreChannelAgent>,
) -> laravel::Result<Redirect> {
    let channel = current.participating_channel(id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;
    let agent = current.agent(form.agent_id).await?;

    match add_agent(&channel, &agent).await {
        Ok(()) => Ok(channels::redirect(current.workspace.id, channel.id)),
        Err(ChannelAgentError::Database(error)) => Err(error),
        Err(refusal @ (ChannelAgentError::Paused | ChannelAgentError::Archived | ChannelAgentError::Maestro)) => {
            Err(InvalidInput::new().with("agent_id", refusal.to_string()).into())
        }
    }
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, agent_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let channel = current.participating_channel(channel_id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;
    let agent = current.agent(agent_id).await?;
    match remove_agent(&channel, &agent).await {
        Ok(()) => {}
        Err(ChannelAgentError::Database(error)) => return Err(error),
        Err(refusal) => inertia::flash("error", refusal.to_string())?,
    }

    Ok(channels::redirect(current.workspace.id, channel.id))
}
