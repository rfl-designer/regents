//! The native tools of the gateway: `read_messages`, `search_messages`, `post_message`, `fetch_attachment`,
//! `instructions_read` and `list_agents`, as the `Agent` itself.

use laravel::model::Relation as _;
use laravel::time::Timestamp;
use regents_protocol::channel::AttachmentRef;
use serde_json::{Value, json};

use crate::actions::attachments::{self, MAX_PER_MESSAGE};
use crate::actions::channel_agents::{colleague_lines, colleagues};
use crate::actions::maestro_reach;
use crate::actions::mcp_gateway::Failure;
use crate::actions::messages::{AgentPostRefused, PublishTarget, publish_from_agent};
use crate::actions::search::{self, Reader};
use crate::models::{Agent, AgentChannelParticipant, Channel, ConversationKind, Member, Message, Run, Workspace};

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

/// The roots of `ids`, named as the tools name them.
async fn named(ids: &[i64]) -> laravel::Result<Vec<(String, Channel)>> {
    let mut roots: Vec<(String, Channel)> = Channel::query()
        .filter(Channel::id.is_in(ids))
        .get()
        .await?
        .into_iter()
        .map(|channel| match channel.kind {
            ConversationKind::Direct => (format!("dm:{}", channel.id), channel),
            _ => (format!("#{}", channel.name), channel),
        })
        .collect();
    roots.sort_by(|a, b| a.0.cmp(&b.0));

    Ok(roots)
}

/// What a call does in a conversation: reading it, or posting and acting in it.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Use {
    Read,
    Act,
}

/// The roots the `Run` uses that way: for the `Maestro`, the reach of its origin `Member` (Spec 4.3); for every other
/// `Agent`, the conversations where it is.
async fn roots_of(run: &Run, agent: &Agent, using: Use) -> laravel::Result<Vec<(String, Channel)>> {
    match maestro_reach::reach_of(run, agent).await? {
        Some(reach) if using == Use::Read => named(&reach.read).await,
        Some(reach) => named(&reach.participate).await,
        None => roots(agent).await,
    }
}

/// `true` when `channel_id`, or the conversation that holds it, is one the `Run` reads.
pub(crate) async fn reads(run: &Run, agent: &Agent, channel_id: i64) -> laravel::Result<bool> {
    if let Some(reach) = maestro_reach::reach_of(run, agent).await? {
        return reach.reads(channel_id).await;
    }
    let root_id = Channel::find_or_fail(channel_id).await?.root_id();

    Ok(roots(agent).await?.iter().any(|(_, root)| root.id == root_id))
}

pub(crate) async fn definitions(run: &Run, agent: &Agent) -> laravel::Result<Vec<Value>> {
    let names: Vec<String> = roots_of(run, agent, Use::Act)
        .await?
        .into_iter()
        .map(|(name, _)| name)
        .collect();
    let conversation = json!({
        "type": "string",
        "description": format!("One of: {}. Omit it for the conversation of this Run.", names.join(", ")),
    });
    let thread = json!({ "type": "integer", "description": "The id of the root message of a Thread." });

    Ok(vec![
        json!({
            "name": "read_messages",
            "description": "Read the messages of a conversation you are in, newest page first, oldest line first. A message with files lists each one (id, name, size, type): call fetch_attachment with the id to read it.",
            "inputSchema": { "type": "object", "properties": {
                "conversation": conversation,
                "thread": thread,
                "before": { "type": "integer", "description": "Only messages with a number below this one." },
            } },
        }),
        json!({
            "name": "search_messages",
            "description": "Search the messages of the conversations you are in, with their threads: the text and the names of the files. Accents, case and plurals do not matter. Put filters in the query: in:#channel (or in:here), from:name (a member or an agent, or from:me), after:YYYY-MM-DD and before:YYYY-MM-DD, days included. Newest first, or best first with order relevance; 50 results a page. Each result shows its conversation, and its thread when it is in one: pass both to read_messages.",
            "inputSchema": { "type": "object", "required": ["query"], "properties": {
                "query": { "type": "string", "description": "Words and filters, for example: reembolso from:ana after:2026-12-01" },
                "order": { "type": "string", "enum": ["date", "relevance"] },
                "page": { "type": "integer", "description": "From 1." },
            } },
        }),
        json!({
            "name": "post_message",
            "description": "Post a new message as yourself. Your final answer is already posted for you: use this only to write somewhere else, or an extra message. An @name of an Agent asks it to work.",
            "inputSchema": { "type": "object", "required": ["text"], "properties": {
                "text": { "type": "string" },
                "conversation": conversation,
                "thread": thread,
                "attachments": {
                    "type": "array",
                    "items": { "type": "string" },
                    "description": "Paths of files to send with the message: up to 10 files of 25 MB each, inside your working folder or the folder of this Run.",
                },
            } },
        }),
        json!({
            "name": "fetch_attachment",
            "description": "Save a file of a message you can read in the folder of this Run, and get its path. Use the id that read_messages shows.",
            "inputSchema": { "type": "object", "required": ["id"], "properties": {
                "id": { "type": "integer", "description": "The id of the file." },
            } },
        }),
        json!({
            "name": "instructions_read",
            "description": "Read your own instructions as they are now: who you are and how you work. An owner or admin of the workspace wrote them.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "list_agents",
            "description": "List the other agents of a conversation you are in, with what each one does.",
            "inputSchema": { "type": "object", "properties": { "conversation": conversation } },
        }),
    ])
}

/// The conversation the call names, or the one of the `Run`, only when the `Agent` is in it.
async fn root_of(run: &Run, agent: &Agent, arguments: &Value, using: Use) -> Result<Channel, Failure> {
    let current = Channel::find_or_fail(run.channel_id).await?;
    let asked = arguments["conversation"].as_str();

    roots_of(run, agent, using)
        .await?
        .into_iter()
        .find(|(name, channel)| match asked {
            Some(asked) => name == asked || name.strip_prefix('#') == Some(asked),
            None => channel.id == current.root_id(),
        })
        .map(|(_, channel)| channel)
        .ok_or_else(|| Failure::Tool("You are not in that conversation.".to_owned()))
}

/// The root, and the root `Message` of the `Thread` when the call is about one.
async fn target(
    run: &Run,
    agent: &Agent,
    arguments: &Value,
    using: Use,
) -> Result<(Channel, Option<Message>), Failure> {
    let root = root_of(run, agent, arguments, using).await?;
    let current = Channel::find_or_fail(run.channel_id).await?;
    let asked = arguments["conversation"].as_str();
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
            let (root, parent) = target(run, agent, arguments, Use::Read).await?;
            read(&root, parent, arguments["before"].as_i64()).await?
        }
        "search_messages" => find(run, agent, arguments).await?,
        "post_message" => {
            let body = arguments["text"].as_str().unwrap_or_default();
            if body.trim().is_empty() || body.contains('\0') || body.chars().count() > BODY_LIMIT {
                return Err(Failure::Tool("`text` needs 1 to 40000 characters.".to_owned()));
            }
            let attachment_ids = attachment_ids(arguments)?;
            let (root, parent) = target(run, agent, arguments, Use::Act).await?;
            let place = match &parent {
                Some(parent) => PublishTarget::Reply { root: &root, parent },
                None => PublishTarget::Conversation(&root),
            };
            match publish_from_agent(run.id, place, body, &attachment_ids).await? {
                Ok(id) => format!("Posted as message {id}."),
                Err(AgentPostRefused::Gone) => return Err(Failure::Tool("You can no longer post there.".to_owned())),
                Err(AgentPostRefused::InvalidAttachments) => {
                    return Err(Failure::Tool(
                        "A file you sent is not yours, is gone or is already in a message. Nothing was posted."
                            .to_owned(),
                    ));
                }
            }
        }
        "fetch_attachment" => return fetch(run, agent, arguments).await,
        "instructions_read" => {
            let current = Agent::find_or_fail(agent.id).await?;
            match current.instructions {
                Some(text) => format!(
                    "Your instructions (revision {}):\n\n{text}",
                    current.instructions_revision
                ),
                None => "You have no instructions.".to_owned(),
            }
        }
        "list_agents" => {
            let others = colleagues(&root_of(run, agent, arguments, Use::Read).await?, agent.id).await?;
            if others.is_empty() {
                "There are no other agents in that conversation.".to_owned()
            } else {
                colleague_lines(&others)
            }
        }
        _ => return Err(Failure::Tool(format!("There is no tool named {name}."))),
    };

    Ok(json!({ "content": [{ "type": "text", "text": text }] }))
}

/// The uploads that the daemon of the `Device` made for this call, by id. A path never gets here: the daemon reads
/// the file, checks where it is, and swaps the paths for these ids.
fn attachment_ids(arguments: &Value) -> Result<Vec<i64>, Failure> {
    if arguments["attachments"]
        .as_array()
        .is_some_and(|paths| !paths.is_empty())
    {
        return Err(Failure::Tool(
            "Files go through the Regents daemon of your Device, and it did not send these.".to_owned(),
        ));
    }
    let Some(ids) = arguments["attachment_ids"].as_array() else {
        return Ok(Vec::new());
    };
    let ids: Option<Vec<i64>> = ids.iter().map(Value::as_i64).collect();

    let distinct = |ids: &Vec<i64>| ids.iter().collect::<std::collections::HashSet<_>>().len() == ids.len();

    ids.filter(|ids| ids.len() <= MAX_PER_MESSAGE && distinct(ids))
        .ok_or_else(|| Failure::Tool(format!("A message takes at most {MAX_PER_MESSAGE} different files.")))
}

/// The reply that tells the daemon which file to save. The daemon downloads it (the server checks the scope again
/// there) and answers the CLI with the path.
async fn fetch(run: &Run, agent: &Agent, arguments: &Value) -> Result<Value, Failure> {
    let attachment = match arguments["id"].as_i64() {
        Some(id) => attachments::in_scope(run, agent, id).await?,
        None => None,
    };
    let Some(attachment) = attachment else {
        return Err(Failure::Tool(
            "There is no file with that id in the conversations you are in.".to_owned(),
        ));
    };
    let reference = AttachmentRef {
        id: attachment.id,
        name: attachment.name.clone(),
        size: attachment.size,
        content_type: attachment.content_type.clone(),
    };

    Ok(json!({
        "content": [{ "type": "text", "text": format!("File {}: the Regents daemon did not save it.", attachments::describe(&attachment)) }],
        "attachment": reference,
    }))
}

/// The results of a search, one `Message` to a line, with the conversation to give `read_messages`.
async fn find(run: &Run, agent: &Agent, arguments: &Value) -> Result<String, Failure> {
    let query = search::Query::parse(arguments["query"].as_str().unwrap_or_default());
    let options = search::Options {
        here: Some(Channel::find_or_fail(run.channel_id).await?.root_id()),
        relevance: arguments["order"].as_str() == Some("relevance"),
        page: arguments["page"].as_i64().unwrap_or(1).clamp(1, search::MAX_PAGE),
    };
    let reach = maestro_reach::reach_of(run, agent).await?;
    let reader = match &reach {
        Some(reach) => reach.search_reader(),
        None => Reader::Agent(agent),
    };
    let found = search::search(reader, &query, options).await?;
    let timezone = Workspace::find_or_fail(agent.workspace_id).await?.timezone;
    if found.hits.is_empty() {
        return Ok("No messages.".to_owned());
    }

    let ids: Vec<i64> = found.hits.iter().map(|hit| hit.message.id).collect();
    let files = attachments::described(&ids).await?;
    let mut lines: Vec<String> = found
        .hits
        .iter()
        .map(|hit| {
            let message = &hit.message;
            let place = match hit.root.kind {
                ConversationKind::Direct => format!("dm:{}", hit.root.id),
                _ => format!("#{}", hit.root.name),
            };
            let place = match (hit.conversation.parent_message_id, hit.conversation.is_task_thread()) {
                (Some(parent), _) => format!("{place} thread {parent}"),
                (None, true) => format!("{place} task thread"),
                (None, false) => place,
            };
            let author = match (message.member.as_ref(), message.agent.as_ref()) {
                (Some(member), _) => member.user.name.clone(),
                (None, Some(agent)) => format!("@{}", agent.name),
                (None, None) => "?".to_owned(),
            };
            let line = format!(
                "[id {} · {place} · number {} · {}] {author}: {}",
                message.id,
                message.sequence,
                local(message.created_at, &timezone),
                hit.snippet.plain()
            );
            match files.get(&message.id) {
                Some(files) => format!("{line}\n  {files}"),
                None => line,
            }
        })
        .collect();
    if found.has_more {
        lines.push(format!(
            "More results: call again with page {}.",
            options.page.max(1) + 1
        ));
    }

    Ok(lines.join("\n"))
}

async fn read(root: &Channel, parent: Option<Message>, before: Option<i64>) -> laravel::Result<String> {
    let timezone = Workspace::find_or_fail(root.workspace_id).await?.timezone;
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
                .filter(
                    Message::channel_id.eq(id)
                        & Message::sequence.lt(before.unwrap_or(i64::MAX))
                        & Message::deleted_at.is_null(),
                )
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
            .filter(Message::id.eq(parent.id) & Message::deleted_at.is_null())
            .first()
            .await?;
        if let Some(root_message) = root_message {
            messages.insert(0, root_message);
        }
    }
    if messages.is_empty() {
        return Ok("No messages.".to_owned());
    }

    let ids: Vec<i64> = messages.iter().map(|message| message.id).collect();
    let files = attachments::described(&ids).await?;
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
            let line = format!(
                "[id {} · number {} · {}] {author}: {}",
                message.id,
                message.sequence,
                local(message.created_at, &timezone),
                message.body
            );
            match files.get(&message.id) {
                Some(files) => format!("{line}\n  {files}"),
                None => line,
            }
        })
        .collect();

    Ok(lines.join("\n"))
}

/// The moment as the conversation shows it, in the timezone of the `Workspace` and with its offset, so the `Agent`
/// quotes the hour the people see.
fn local(at: Timestamp, timezone: &str) -> String {
    at.in_tz(timezone).map_or_else(
        |_| at.to_string(),
        |zoned| zoned.strftime("%Y-%m-%d %H:%M %:z").to_string(),
    )
}
