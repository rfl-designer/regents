//! The `Wiki` tools of the gateway, inside the reach of `read_messages`, and the `AgentMemory` tools of the `Agent`.

use serde_json::{Value, json};

use crate::actions::agent_memory::{self, MEMORY_LIMIT, MemoryError};
use crate::actions::maestro_reach;
use crate::actions::mcp_gateway::Failure;
use crate::actions::run_origin;
use crate::actions::wiki::{self, Draft, Entry, Reach, WriteError, Writer};
use laravel::db;

use crate::models::{Agent, AgentMemory, Channel, ChannelVisibility, Run, WikiPage};

pub(crate) fn definitions() -> Vec<Value> {
    let channel = json!({
        "type": "string",
        "description": "`workspace` or a #channel you are in. Omit it to use this channel, the workspace and your public channels; a page of another private channel needs its name here.",
    });

    vec![
        json!({
            "name": "wiki_search",
            "description": "Search the wiki of this workspace: pages of the workspace and of the channels you are in. Accents, case and plurals do not matter. Use 1 to 3 key words. With no query, list the index (title and summary).",
            "inputSchema": { "type": "object", "properties": {
                "query": { "type": "string", "description": "Words to find in titles, summaries and content." },
                "channel": channel,
            } },
        }),
        json!({
            "name": "wiki_read",
            "description": "Read a wiki page: its content, summary, revision and the pages that link to it. Cite it as [[Title]].",
            "inputSchema": { "type": "object", "required": ["title"], "properties": {
                "title": { "type": "string" },
                "channel": channel,
            } },
        }),
        json!({
            "name": "wiki_write",
            "description": "Create a wiki page (no base_revision) or replace one (base_revision = the revision you read). Link other pages with [[Title]]. A stale base_revision writes nothing and returns the current page.",
            "inputSchema": { "type": "object", "required": ["title", "summary", "content"], "properties": {
                "title": { "type": "string", "description": "Up to 120 characters, no [ or ]." },
                "summary": { "type": "string", "description": "One line, up to 200 characters." },
                "content": { "type": "string", "description": "Markdown, up to 100,000 bytes. The page shows the title already: do not start with it as a heading." },
                "channel": { "type": "string", "description": "`workspace` or a #channel you are in. Omit it to replace the page wiki_read finds (with base_revision), or to create in this channel when it is private, else in the workspace." },
                "base_revision": { "type": "integer" },
            } },
        }),
        json!({
            "name": "memory_read",
            "description": "Read your memory: the one document you keep across all your conversations, and its revision.",
            "inputSchema": { "type": "object", "properties": {} },
        }),
        json!({
            "name": "memory_write",
            "description": "Replace your whole memory (at most 16384 bytes). base_revision is the revision you read, 0 for an empty memory. A stale base_revision writes nothing and returns the current memory.",
            "inputSchema": { "type": "object", "required": ["content", "base_revision"], "properties": {
                "content": { "type": "string", "description": "Markdown, the whole memory." },
                "base_revision": { "type": "integer" },
            } },
        }),
    ]
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<String, Failure> {
    let refused = |message: &str| Failure::Tool(message.to_owned());
    if name.starts_with("memory_") {
        return memory(run, agent, name, arguments).await;
    }
    let maestro = maestro_reach::reach_of(run, agent).await?;
    let reach = match &maestro {
        Some(maestro) => maestro.wiki_reach().await?,
        None => Reach::of_agent(agent.workspace_id, agent.id).await?,
    };
    let root = Channel::find_or_fail(Channel::find_or_fail(run.channel_id).await?.root_id()).await?;
    let current = Some(root.id).filter(|id| reach.holds(Some(*id)));
    let private_here = current.is_some() && root.visibility == ChannelVisibility::Private;
    let scope = match arguments["channel"].as_str().filter(|name| !name.trim().is_empty()) {
        Some(name) => Some(
            wiki::scope_named(&reach, name)
                .await?
                .ok_or_else(|| refused("You are not in that channel."))?,
        ),
        None => None,
    };
    let text = |key: &str| arguments[key].as_str().unwrap_or_default();
    // The other private channels of the Agent stay out, as a person of this conversation sees, unless one is named.
    let limited = reach.without_other_private(current).await?;
    let seen = match scope {
        Some(Some(id)) if !limited.holds(Some(id)) => Reach {
            workspace_id: reach.workspace_id,
            channel_ids: reach.channel_ids.clone(),
        },
        _ => limited,
    };

    match name {
        "wiki_search" => {
            let query = text("query").trim();
            let entries = if query.is_empty() {
                wiki::index(&seen, scope.flatten().or(current)).await?
            } else {
                wiki::search(&seen, query, scope.map(|scope| scope.unwrap_or(0))).await?
            };
            if entries.is_empty() {
                return Ok("No pages.".to_owned());
            }

            Ok(entries.iter().map(Entry::line).collect::<Vec<_>>().join("\n"))
        }
        "wiki_read" => {
            let page = wiki::find(&seen, text("title").trim(), scope, current)
                .await?
                .ok_or_else(|| refused("There is no page with that title within your reach."))?;
            let backlinks = wiki::backlinks(&seen, &page).await?;

            Ok(render(&page, &backlinks).await?)
        }
        "wiki_write" => {
            let Some(content) = arguments["content"].as_str() else {
                return Err(refused("content is required: the whole page in Markdown."));
            };
            let draft = Draft {
                title: text("title"),
                summary: text("summary"),
                content,
            };
            let base = revision_of(&arguments["base_revision"])?;
            // A replace with no channel finds the page as wiki_read does, so it never forks a copy into the workspace.
            // A new page of a private channel stays in it, so its facts never reach every member by default.
            // A new page with no channel and the title of a page wiki_read finds would fork a second page.
            let found = match (scope, base) {
                (None, _) => wiki::find(&seen, draft.title.trim(), None, current).await?,
                _ => None,
            };
            let scope = match (scope, base) {
                (None, Some(_)) => found.map(|page| page.channel_id),
                (None, None) => match found {
                    Some(page) => {
                        return Err(Failure::Tool(format!(
                            "Nothing was saved: [[{}]] exists in {} at revision {}. Read it with wiki_read and write with base_revision {}, or pass channel to create a page in another scope.",
                            page.title,
                            label_of(page.channel_id).await?,
                            page.revision,
                            page.revision,
                        )));
                    }
                    None if private_here => Some(current),
                    None if current.is_none() => {
                        return Err(refused(
                            "Nothing was saved: this conversation is not a channel. Say where with channel: \"workspace\" (every member sees it) or a #channel you are in.",
                        ));
                    }
                    None => None,
                },
                (scope, _) => scope,
            };
            // The `Maestro` writes only in the `Workspace` or a `Channel` where its origin `Member` is (Spec 4.3).
            if let (Some(maestro), Some(channel_id)) = (&maestro, scope.flatten())
                && !maestro.participates(channel_id).await?
            {
                return Err(refused("You are not in that channel."));
            }
            match wiki::write(
                agent.workspace_id,
                scope.flatten(),
                &draft,
                base,
                Writer::Agent(agent.id),
            )
            .await?
            {
                Ok(page) => Ok(format!(
                    "Saved [[{}]] in {} at revision {}.",
                    page.title,
                    label_of(page.channel_id).await?,
                    page.revision
                )),
                Err(WriteError::Invalid(reason)) => Err(refused(reason)),
                Err(WriteError::Taken) => Err(refused("Another page of this scope has that title.")),
                Err(WriteError::Conflict(page)) => Err(Failure::Tool(format!(
                    "Nothing was saved: the page is at revision {} now. Merge with it and write again with base_revision {}.\n\n{}",
                    page.revision,
                    page.revision,
                    render(&page, &[]).await?,
                ))),
            }
        }
        _ => Err(refused(&format!("There is no tool named {name}."))),
    }
}

async fn render(page: &WikiPage, backlinks: &[Entry]) -> laravel::Result<String> {
    let channel_name = match page.channel_id {
        Some(id) => Some(Channel::find_or_fail(id).await?.name),
        None => None,
    };
    let mut text = format!(
        "# {}\nScope: {} · revision {}\nSummary: {}\n\n{}",
        page.title,
        wiki::scope_label(channel_name.as_deref()),
        page.revision,
        page.summary,
        page.content
    );
    if !backlinks.is_empty() {
        text.push_str("\n\nLinked from:\n");
        text.push_str(&backlinks.iter().map(Entry::line).collect::<Vec<_>>().join("\n"));
    }

    Ok(text)
}

/// An optional `base_revision`: a number in the range of a revision, or a refusal.
fn revision_of(value: &Value) -> Result<Option<i32>, Failure> {
    match value {
        Value::Null => Ok(None),
        value => value
            .as_i64()
            .and_then(|base| i32::try_from(base).ok())
            .map(Some)
            .ok_or_else(|| Failure::Tool("base_revision must be the revision number you read.".to_owned())),
    }
}

async fn memory(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<String, Failure> {
    match name {
        "memory_read" => Ok(memory_text(agent_memory::of(agent.id).await?.as_ref())),
        "memory_write" => {
            let Some(base) = revision_of(&arguments["base_revision"])? else {
                return Err(Failure::Tool(
                    "base_revision is required: the revision you read, 0 for an empty memory.".to_owned(),
                ));
            };
            let Some(content) = arguments["content"].as_str() else {
                return Err(Failure::Tool(
                    "content is required: the whole memory in Markdown.".to_owned(),
                ));
            };
            match agent_memory::write(agent.id, content, base, Writer::Agent(agent.id)).await? {
                Ok(memory) => {
                    // The session wrote this text itself: the next `Run` of the session does not send it back.
                    let (run_id, revision) = (run.id, memory.revision);
                    let (agent_id, channel_id, version) = (run.agent_id, run.channel_id, run.session_version);
                    let key = run_origin::session_key(run, agent).await?;
                    db::query!("UPDATE runs SET memory_revision = {revision} WHERE id = {run_id}")
                        .update()
                        .await?;
                    db::query!(
                        "UPDATE agent_sessions SET memory_revision = {revision}
                         WHERE agent_id = {agent_id} AND channel_id = {channel_id} AND version = {version}
                           AND origin_member_id = {key} AND has_started"
                    )
                    .update()
                    .await?;
                    Ok(format!("Saved your memory at revision {revision}."))
                }
                Err(MemoryError::TooLong(bytes)) => Err(Failure::Tool(format!(
                    "Nothing was saved: {bytes} bytes is over the limit of {MEMORY_LIMIT}. Condense the memory and write it again."
                ))),
                Err(MemoryError::Conflict(current)) => Err(Failure::Tool(format!(
                    "Nothing was saved: your memory changed. Merge with it and write again with its revision.\n\n{}",
                    memory_text(current.as_ref())
                ))),
            }
        }
        _ => Err(Failure::Tool(format!("There is no tool named {name}."))),
    }
}

fn memory_text(memory: Option<&AgentMemory>) -> String {
    match memory {
        Some(memory) => format!("Revision {}\n\n{}", memory.revision, memory.content),
        None => "Revision 0: your memory is empty.".to_owned(),
    }
}

/// "the workspace", or the `#name` of the `Channel`, with "(private)" when it is one: who sees what was written.
async fn label_of(channel_id: Option<i64>) -> laravel::Result<String> {
    Ok(match channel_id {
        None => "the workspace".to_owned(),
        Some(id) => {
            let channel = Channel::find_or_fail(id).await?;
            match channel.visibility {
                ChannelVisibility::Private => format!("#{} (private)", channel.name),
                ChannelVisibility::Public => format!("#{}", channel.name),
            }
        }
    })
}
