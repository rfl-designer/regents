//! The `Wiki` tools of the gateway, inside the reach of `read_messages`.

use serde_json::{Value, json};

use crate::actions::mcp_gateway::Failure;
use crate::actions::wiki::{self, Draft, Entry, Reach, WriteError, Writer};
use crate::models::{Agent, Channel, Run, WikiPage};

pub(crate) fn definitions() -> Vec<Value> {
    let channel = json!({
        "type": "string",
        "description": "`workspace` or a #channel you are in. Omit it to use this channel, then the workspace.",
    });

    vec![
        json!({
            "name": "wiki_search",
            "description": "Search the wiki of this workspace: pages of the workspace and of the channels you are in. Accents and case do not matter. With no query, list the index (title and summary).",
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
                "content": { "type": "string", "description": "Markdown, up to 100 KB." },
                "channel": { "type": "string", "description": "`workspace` (the default) or a #channel you are in." },
                "base_revision": { "type": "integer" },
            } },
        }),
    ]
}

pub(crate) async fn run(run: &Run, agent: &Agent, name: &str, arguments: &Value) -> Result<String, Failure> {
    let refused = |message: &str| Failure::Tool(message.to_owned());
    let reach = Reach::of_agent(agent.workspace_id, agent.id).await?;
    let current = Some(Channel::find_or_fail(run.channel_id).await?.root_id()).filter(|id| reach.holds(Some(*id)));
    let scope = match arguments["channel"].as_str().filter(|name| !name.trim().is_empty()) {
        Some(name) => Some(
            wiki::scope_named(&reach, name)
                .await?
                .ok_or_else(|| refused("You are not in that channel."))?,
        ),
        None => None,
    };
    let text = |key: &str| arguments[key].as_str().unwrap_or_default();

    match name {
        "wiki_search" => {
            let query = text("query").trim();
            let entries = if query.is_empty() {
                wiki::index(&reach, scope.flatten().or(current)).await?
            } else {
                wiki::search(&reach, query, scope.map(|scope| scope.unwrap_or(0))).await?
            };
            if entries.is_empty() {
                return Ok("No pages.".to_owned());
            }

            Ok(entries.iter().map(line).collect::<Vec<_>>().join("\n"))
        }
        "wiki_read" => {
            let page = wiki::find(&reach, text("title").trim(), scope, current)
                .await?
                .ok_or_else(|| refused("There is no page with that title within your reach."))?;
            let backlinks = wiki::backlinks(&reach, &page).await?;

            Ok(render(&page, &backlinks).await?)
        }
        "wiki_write" => {
            let draft = Draft {
                title: text("title"),
                summary: text("summary"),
                content: text("content"),
            };
            let base = arguments["base_revision"].as_i64().map(|base| base as i32);
            match wiki::write(
                agent.workspace_id,
                scope.flatten(),
                &draft,
                base,
                Writer::Agent(agent.id),
            )
            .await?
            {
                Ok(page) => Ok(format!("Saved [[{}]] at revision {}.", page.title, page.revision)),
                Err(WriteError::Invalid(reason)) => Err(refused(reason)),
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

fn line(entry: &Entry) -> String {
    format!(
        "- [[{}]] ({}, revision {}): {}",
        entry.title,
        wiki::scope_label(entry.channel_name.as_deref()),
        entry.revision,
        entry.summary
    )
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
        text.push_str(&backlinks.iter().map(line).collect::<Vec<_>>().join("\n"));
    }

    Ok(text)
}
