use std::collections::HashMap;

use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde::Serialize;

use crate::actions::search::{self, Hit, Options, Part, Reader, Snippet};
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{AttachmentPayload, Author, ConversationKind, DirectInfo, Task, conversation_label};

#[laravel::query]
pub struct SearchQuery {
    /// The words and, as typed, the filters `in:`, `from:`, `after:` and `before:`.
    pub q: Option<String>,
    /// The filters of the form: each one joins `q` as if typed.
    pub channel: Option<String>,
    pub from: Option<String>,
    pub after: Option<String>,
    pub before: Option<String>,
    /// `relevance`, or the date by default.
    pub order: Option<String>,
    pub page: Option<i64>,
    /// The conversation the field was in: what `in:aqui` means.
    pub here: Option<i64>,
}

#[derive(Serialize)]
struct Found {
    id: i64,
    /// The `Message` in its context.
    href: String,
    author: Author,
    conversation: String,
    in_thread: bool,
    created_at: Timestamp,
    snippet: Snippet,
    files: Vec<ResultFile>,
}

#[derive(Serialize)]
struct ResultFile {
    #[serde(flatten)]
    attachment: AttachmentPayload,
    marked: Vec<Part>,
}

/// The `Message`s the `Member` reads that hold the words and pass the filters.
pub async fn index(current: CurrentMember, Query(query): Query<SearchQuery>) -> laravel::Result<Page> {
    let mut input = query.q.clone().unwrap_or_default();
    for (key, value) in [
        ("in", &query.channel),
        ("from", &query.from),
        ("after", &query.after),
        ("before", &query.before),
    ] {
        if let Some(value) = value.as_deref().filter(|value| !value.trim().is_empty()) {
            input.push_str(&format!(" {key}:{}", value.split_whitespace().collect::<String>()));
        }
    }
    let parsed = search::Query::parse(&input);
    let relevance = query.order.as_deref() == Some("relevance");
    let page = query.page.unwrap_or(1).max(1);
    let options = Options {
        here: query.here,
        relevance,
        page,
    };
    let found = search::search(Reader::Member(&current.member), &parsed, options).await?;
    let searched = !input.trim().is_empty();

    let mut directs: HashMap<i64, DirectInfo> = HashMap::new();
    let mut results = Vec::with_capacity(found.hits.len());
    for hit in found.hits {
        if hit.root.kind == ConversationKind::Direct && !directs.contains_key(&hit.root.id) {
            directs.insert(hit.root.id, DirectInfo::of(&hit.root).await?);
        }
        let direct = directs.get(&hit.root.id);
        results.push(payload(&current, hit, direct).await?);
    }

    Ok(inertia::render(
        "search/Index",
        props! {
            shell => shell_props(&current).await?,
            q => query.q.unwrap_or_default(),
            channel => query.channel.unwrap_or_default(),
            from => query.from.unwrap_or_default(),
            after => query.after.unwrap_or_default(),
            before => query.before.unwrap_or_default(),
            order => if relevance { "relevance" } else { "date" },
            page => page,
            here => query.here,
            searched => searched,
            results => results,
            has_more => found.has_more,
        },
    ))
}

async fn payload(current: &CurrentMember, hit: Hit, direct: Option<&DirectInfo>) -> laravel::Result<Found> {
    let Hit {
        message,
        conversation,
        root,
        snippet,
        files,
    } = hit;
    let channels = format!("/workspaces/{}/channels/{}", current.workspace.id, root.id);
    let href = match (conversation.parent_message_id, conversation.is_task_thread()) {
        (Some(parent), _) => format!("{channels}?thread={parent}&message={0}#message-{0}", message.id),
        (None, true) => match Task::query()
            .filter(Task::channel_id.eq(conversation.id))
            .first()
            .await?
        {
            Some(task) => format!("{channels}?view=board&task={}", task.id),
            None => channels,
        },
        (None, false) => format!("{channels}?message={0}#message-{0}", message.id),
    };

    Ok(Found {
        id: message.id,
        href,
        author: Author::of(&message),
        conversation: conversation_label(&conversation, &root, current.member.id, direct),
        in_thread: conversation.kind == ConversationKind::Thread,
        created_at: message.created_at,
        snippet,
        files: files
            .into_iter()
            .map(|file| ResultFile {
                attachment: file.attachment.payload(),
                marked: file.name,
            })
            .collect(),
    })
}
