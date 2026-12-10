//! The native tools of the gateway: `read_messages` and `post_message`, as the `Agent` itself.

use laravel::model::Relation as _;
use serde_json::{Value, json};

use crate::actions::mcp_gateway::Failure;
use crate::actions::messages::{PublishTarget, publish_from_agent};
use crate::models::{Agent, AgentChannelParticipant, Channel, ConversationKind, Member, Message, Run};

const PAGE: u64 = 30;
const BODY_LIMIT: usize = 40_000;

/// The roots where the `Agent` is: its `Channel`s and its `DirectMessage`s.
async fn roots(agent: &Agent) -> laravel::Result<Vec<(String, Channel)>> {
    let mut roots: Vec<(String, Channel)> = AgentChannelParticipant::query()
        .with(AgentChannelParticipant::channel)
        .filter(AgentChannelParticipant::agent_id.eq(agent.id))
        .get()
        .await?
        .into_iter()
        .filter(|participant| participant.channel.kind == ConversationKind::Channel)
        .map(|participant| {
            let channel = Channel::clone(&participant.channel);
            (format!("#{}", channel.name), channel)
        })
        .collect();
    let directs = Channel::query()
        .filter(Channel::direct_agent_id.eq(agent.id))
        .order_by(Channel::id)
        .get()
        .await?;
    roots.extend(
        directs
            .into_iter()
            .map(|channel| (format!("dm:{}", channel.id), channel)),
    );
    roots.sort_by(|a, b| a.0.cmp(&b.0));

    Ok(roots)
}

/// `true` when `channel_id`, or the conversation that holds it, is one where the `Agent` is.
pub(crate) async fn reads(agent: &Agent, channel_id: i64) -> laravel::Result<bool> {
    let root_id = Channel::find_or_fail(channel_id).await?.root_id();

    Ok(roots(agent).await?.iter().any(|(_, root)| root.id == root_id))
}

pub(crate) async fn definitions(agent: &Agent) -> laravel::Result<Vec<Value>> {
    let names: Vec<String> = roots(agent).await?.into_iter().map(|(name, _)| name).collect();
    let conversation = json!({
        "type": "string",
        "description": format!("One of: {}. Omit it for the conversation of this Run.", names.join(", ")),
    });
    let thread = json!({ "type": "integer", "description": "The id of the root message of a Thread." });

    Ok(vec![
        json!({
            "name": "read_messages",
            "description": "Read the messages of a conversation you are in, newest page first, oldest line first.",
            "inputSchema": { "type": "object", "properties": {
                "conversation": conversation,
                "thread": thread,
                "before": { "type": "integer", "description": "Only messages with a number below this one." },
            } },
        }),
        json!({
            "name": "post_message",
            "description": "Post a new message as yourself. Your final answer is already posted for you: use this only to write somewhere else, or an extra message. An @name of an Agent asks it to work.",
            "inputSchema": { "type": "object", "required": ["text"], "properties": {
                "text": { "type": "string" },
                "conversation": conversation,
                "thread": thread,
            } },
        }),
    ])
}

/// The root, and the root `Message` of the `Thread` when the call is about one.
async fn target(run: &Run, agent: &Agent, arguments: &Value) -> Result<(Channel, Option<Message>), Failure> {
    let current = Channel::find_or_fail(run.channel_id).await?;
    let asked = arguments["conversation"].as_str();
    let root = roots(agent)
        .await?
        .into_iter()
        .find(|(name, channel)| match asked {
            Some(asked) => name == asked || name.strip_prefix('#') == Some(asked),
            None => channel.id == current.root_id(),
        })
        .map(|(_, channel)| channel)
        .ok_or_else(|| Failure::Tool("You are not in that conversation.".to_owned()))?;
    // The conversation of a `Run` of a `Task` is its `Thread`, which has no root `Message`.
    if current.is_task_thread() && asked.is_none() && arguments["thread"].is_null() {
        return Ok((current, None));
    }
    let parent_id = match arguments["thread"].as_i64() {
        Some(id) => Some(id),
        None if asked.is_none() => current.parent_message_id,
        None => None,
    };
    let parent = match parent_id {
        Some(id) => Some(
            Message::query()
                .filter(Message::id.eq(id) & Message::channel_id.eq(root.id))
                .first()
                .await?
                .ok_or_else(|| Failure::Tool("That conversation has no root message with this id.".to_owned()))?,
        ),
        None => None,
    };

    Ok((root, parent))
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<Value, Failure> {
    let text = match name {
        "read_messages" => {
            let (root, parent) = target(run, agent, arguments).await?;
            read(&root, parent, arguments["before"].as_i64()).await?
        }
        "post_message" => {
            let body = arguments["text"].as_str().unwrap_or_default();
            if body.trim().is_empty() || body.contains('\0') || body.chars().count() > BODY_LIMIT {
                return Err(Failure::Tool("`text` needs 1 to 40000 characters.".to_owned()));
            }
            let (root, parent) = target(run, agent, arguments).await?;
            let place = match &parent {
                Some(parent) => PublishTarget::Reply { root: &root, parent },
                None => PublishTarget::Conversation(&root),
            };
            let id = publish_from_agent(run.id, place, body)
                .await?
                .ok_or_else(|| Failure::Tool("You can no longer post there.".to_owned()))?;
            format!("Posted as message {id}.")
        }
        _ => return Err(Failure::Tool(format!("There is no tool named {name}."))),
    };

    Ok(json!({ "content": [{ "type": "text", "text": text }] }))
}

async fn read(root: &Channel, parent: Option<Message>, before: Option<i64>) -> laravel::Result<String> {
    let conversation_id = match &parent {
        Some(parent) => Channel::query()
            .filter(Channel::parent_message_id.eq(parent.id))
            .first()
            .await?
            .map(|thread| thread.id),
        None => Some(root.id),
    };
    let mut messages = match conversation_id {
        Some(id) => {
            Message::query()
                .with((Message::member.with(Member::user), Message::agent, Message::routine))
                .filter(Message::channel_id.eq(id) & Message::sequence.lt(before.unwrap_or(i64::MAX)))
                .order_by(Message::sequence.desc())
                .limit(PAGE)
                .get()
                .await?
        }
        None => Vec::new(),
    };
    messages.reverse();
    if let Some(parent) = parent {
        let root_message = Message::query()
            .with((Message::member.with(Member::user), Message::agent, Message::routine))
            .filter(Message::id.eq(parent.id))
            .first_or_fail()
            .await?;
        messages.insert(0, root_message);
    }
    if messages.is_empty() {
        return Ok("No messages.".to_owned());
    }

    let lines: Vec<String> = messages
        .iter()
        .map(|message| {
            let author = match (
                message.member.as_ref(),
                message.agent.as_ref(),
                message.routine.as_ref(),
            ) {
                (Some(member), _, _) => member.user.name.clone(),
                (None, Some(agent), _) => format!("@{}", agent.name),
                (None, None, Some(routine)) => format!("Routine · {}", routine.name),
                (None, None, None) => "?".to_owned(),
            };
            format!(
                "[id {} · number {} · {}] {author}: {}",
                message.id, message.sequence, message.created_at, message.body
            )
        })
        .collect();

    Ok(lines.join("\n"))
}
