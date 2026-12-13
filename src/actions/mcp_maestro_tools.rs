//! The management tools of the `Maestro` (Spec 4.4): each one does what its origin `Member` could do on the screen,
//! with the action the screen uses and the `Member` in place of the one of the screen.

use serde_json::{Value, json};

use crate::actions::channel_agents::{self, ChannelAgentError};
use crate::actions::channels::{self, ChannelError};
use crate::actions::maestro_reach::{self, MaestroReach};
use crate::actions::mcp_gateway::Failure;
use crate::actions::mentions::handle_of;
use crate::actions::run_origin;
use crate::models::{
    Agent, AgentChannelParticipant, Channel, ChannelParticipant, ChannelVisibility, ConversationKind, Member, Run,
    User, normalize_name,
};

const TOOLS: [&str; 3] = ["create_channel", "invite_to_channel", "remove_from_channel"];

/// `true` for the names of the management tools: the gateway sends them here, never to the other routes.
pub(crate) fn handles(name: &str) -> bool {
    TOOLS.contains(&name)
}

/// The management tools, only for the `Maestro`.
pub(crate) fn definitions(agent: &Agent) -> Vec<Value> {
    if !agent.is_maestro {
        return Vec::new();
    }
    let channel = json!({ "type": "string", "description": "The #channel, one the person who asked is in." });

    vec![
        json!({
            "name": "create_channel",
            "description": "Create a channel for the person who asked: they create it and take part in it, and you are in it.",
            "inputSchema": { "type": "object", "required": ["name", "visibility"], "properties": {
                "name": { "type": "string", "description": "Letters, numbers and hyphens, up to 80." },
                "visibility": { "type": "string", "enum": ["public", "private"] },
            } },
        }),
        json!({
            "name": "invite_to_channel",
            "description": "Put an agent in a channel, or a member in a private channel. Members join public channels by themselves.",
            "inputSchema": { "type": "object", "required": ["channel", "who"], "properties": {
                "channel": channel,
                "who": { "type": "string", "description": "@agent, the handle of a member, or the id an ambiguous name shows." },
            } },
        }),
        json!({
            "name": "remove_from_channel",
            "description": "Take an agent out of a channel. It stops its runs there. Members leave by themselves.",
            "inputSchema": { "type": "object", "required": ["channel", "agent"], "properties": {
                "channel": channel,
                "agent": { "type": "string", "description": "@agent, or its id." },
            } },
        }),
    ]
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<Value, Failure> {
    let reach = match agent.is_maestro {
        true => maestro_reach::reach_of(run, agent).await?,
        false => None,
    };
    let Some(reach) = reach else {
        return Err(refused(format!("There is no tool named {name}.")));
    };
    let Some(origin) = run_origin::origin_member(run).await? else {
        return Err(refused("This request has no origin Member."));
    };
    let text = |key: &str| arguments[key].as_str().unwrap_or_default().trim().to_owned();

    let said = match name {
        "create_channel" => {
            let visibility = match text("visibility").as_str() {
                "public" => ChannelVisibility::Public,
                "private" => ChannelVisibility::Private,
                _ => return Err(refused("visibility is public or private.")),
            };
            match channels::create_channel(&origin, &text("name"), visibility).await {
                Ok(channel) => format!("Created #{} ({}).", channel.name, visibility_word(&channel)),
                Err(ChannelError::InvalidName) => return Err(refused("Use letters, numbers and hyphens.")),
                Err(ChannelError::NameTaken) => return Err(refused("A channel with this name already exists.")),
                Err(ChannelError::Database(error)) => return Err(error.into()),
            }
        }
        "invite_to_channel" => {
            let channel = joined_channel(&reach, &text("channel")).await?;
            let who = text("who");
            match resolve(Kind::Who, &who, &reach).await? {
                Resolved::Agent(invited) => {
                    if in_channel(&channel, &invited).await? {
                        return Ok(reply(format!("Already in #{}.", channel.name)));
                    }
                    channel_agents::add_agent(&channel, &invited)
                        .await
                        .map_err(agent_refusal)?;
                    format!("Invited @{} to #{}.", invited.name, channel.name)
                }
                Resolved::Member(member, user) => {
                    if channel.visibility == ChannelVisibility::Public {
                        return Err(refused("Members join public channels by themselves."));
                    }
                    let inside = ChannelParticipant::query()
                        .filter(
                            ChannelParticipant::channel_id.eq(channel.id) & ChannelParticipant::member_id.eq(member.id),
                        )
                        .exists()
                        .await?;
                    if inside {
                        return Ok(reply(format!("Already in #{}.", channel.name)));
                    }
                    channels::add_participant(&member, &channel).await?;
                    format!("Added {} to #{}.", user.name, channel.name)
                }
                Resolved::Channel(_) => unreachable!("who names an agent or a member"),
            }
        }
        "remove_from_channel" => {
            let channel = joined_channel(&reach, &text("channel")).await?;
            let named = text("agent");
            let removed = match resolve(Kind::Agent, &named, &reach).await {
                Ok(Resolved::Agent(removed)) => removed,
                Ok(_) => unreachable!("agent names an agent"),
                // A handle of a `Member` gets the reason, not "there is no agent".
                Err(missing) => match resolve(Kind::Member, &named, &reach).await {
                    Ok(_) => return Err(refused("A Member cannot remove another Member.")),
                    Err(_) => return Err(missing),
                },
            };
            if removed.is_maestro {
                return Err(refused("The maestro does not leave the channels."));
            }
            if !in_channel(&channel, &removed).await? {
                return Ok(reply(format!("Not in #{}.", channel.name)));
            }
            channel_agents::remove_agent(&channel, &removed)
                .await
                .map_err(agent_refusal)?;
            format!("Removed @{} from #{}.", removed.name, channel.name)
        }
        _ => return Err(refused(format!("There is no tool named {name}."))),
    };

    Ok(reply(said))
}

fn reply(text: String) -> Value {
    json!({ "content": [{ "type": "text", "text": text }] })
}

fn refused(text: impl Into<String>) -> Failure {
    Failure::Tool(text.into())
}

fn visibility_word(channel: &Channel) -> &'static str {
    match channel.visibility {
        ChannelVisibility::Public => "public",
        ChannelVisibility::Private => "private",
    }
}

fn agent_refusal(error: ChannelAgentError) -> Failure {
    match error {
        ChannelAgentError::Archived => refused("This Agent is archived."),
        ChannelAgentError::Paused => refused("This Agent is paused."),
        ChannelAgentError::Maestro => refused("The maestro does not leave the channels."),
        ChannelAgentError::Database(error) => error.into(),
    }
}

async fn in_channel(channel: &Channel, agent: &Agent) -> laravel::Result<bool> {
    AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::channel_id.eq(channel.id) & AgentChannelParticipant::agent_id.eq(agent.id))
        .exists()
        .await
}

/// The `Channel` the call names, when the origin `Member` takes part in it.
async fn joined_channel(reach: &MaestroReach, raw: &str) -> Result<Channel, Failure> {
    let Resolved::Channel(channel) = resolve(Kind::Channel, raw, reach).await? else {
        unreachable!("channel names a channel");
    };
    if !reach.participate.contains(&channel.id) {
        return Err(refused("You are not in that conversation."));
    }

    Ok(channel)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// `#name`, or the name, of a `Channel` the origin `Member` sees.
    Channel,
    /// `@name` of an `Agent` of the `Workspace` that is not archived.
    Agent,
    /// The handle of an active `Member`.
    Member,
    /// An `Agent` with `@`, else a `Member`.
    Who,
}

enum Resolved {
    Channel(Channel),
    Agent(Agent),
    Member(Member, User),
}

/// The record `raw` names in the reach. Each kind takes the id too, the one an ambiguous name shows. A name that does
/// not exist, or that the origin `Member` does not see, gives the same error.
async fn resolve(kind: Kind, raw: &str, reach: &MaestroReach) -> Result<Resolved, Failure> {
    let id = raw.trim_start_matches(['#', '@']).parse::<i64>().ok();
    let kind = match kind {
        Kind::Who if raw.starts_with('@') => Kind::Agent,
        Kind::Who => Kind::Member,
        kind => kind,
    };
    let word = match kind {
        Kind::Channel => "channel",
        Kind::Agent => "agent",
        _ => "member",
    };
    let missing = || refused(format!("There is no {word} named {raw}."));
    if raw.is_empty() {
        return Err(missing());
    }

    match kind {
        Kind::Channel => {
            let name = normalize_name(raw.trim_start_matches('#'));
            let found = Channel::query()
                .filter(Channel::id.is_in(&reach.read) & Channel::kind.eq(ConversationKind::Channel))
                .get()
                .await?
                .into_iter()
                .find(|channel| channel.name == name || Some(channel.id) == id);

            found.map(Resolved::Channel).ok_or_else(missing)
        }
        Kind::Agent => {
            let name = raw.trim_start_matches('@').to_lowercase();
            let found = Agent::query()
                .filter(Agent::workspace_id.eq(reach.workspace_id) & Agent::archived_at.is_null())
                .get()
                .await?
                .into_iter()
                .find(|agent| agent.name.to_lowercase() == name || Some(agent.id) == id);

            found.map(Resolved::Agent).ok_or_else(missing)
        }
        _ => {
            let handle = raw.trim_start_matches('@').to_lowercase();
            let mut found = Vec::new();
            for member in Member::query()
                .filter(Member::workspace_id.eq(reach.workspace_id) & Member::removed_at.is_null())
                .order_by(Member::id)
                .get()
                .await?
            {
                let user = User::find_or_fail(member.user_id).await?;
                if Some(member.id) == id || handle_of(&user.name, &user.email, member.id) == handle {
                    found.push((member, user));
                }
            }
            match found.len() {
                0 => Err(missing()),
                1 => {
                    let (member, user) = found.remove(0);
                    Ok(Resolved::Member(member, user))
                }
                _ => {
                    let list: Vec<String> = found
                        .iter()
                        .map(|(member, user)| format!("{} ({}, id {})", user.name, user.email, member.id))
                        .collect();
                    Err(refused(format!(
                        "Ambiguous name {raw}: {}. Use the id.",
                        list.join(", ")
                    )))
                }
            }
        }
    }
}
