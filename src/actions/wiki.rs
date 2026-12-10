//! The `Wiki`: search, read and write of `WikiPage`s inside the reach of whoever asks.

use laravel::db;
use laravel::time::{Timestamp, ZonedDateTime};

use crate::actions::messages::recipient_user_ids;
use crate::events::WikiUpdated;
use crate::models::{
    AgentChannelParticipant, Channel, ChannelParticipant, ChannelVisibility, ConversationKind, Member, WikiPage,
    WikiPageRevision,
};

pub const TITLE_LIMIT: usize = 120;
pub const SUMMARY_LIMIT: usize = 200;
pub const CONTENT_LIMIT: usize = 100_000;
pub const INDEX_LIMIT: i64 = 100;
pub const SEARCH_LIMIT: i64 = 20;

/// The scopes one writer may see: the `Workspace` and these `Channel`s.
pub struct Reach {
    pub workspace_id: i64,
    pub channel_ids: Vec<i64>,
}

impl Reach {
    /// The `Workspace` of the `Agent` and the `Channel`s it is in, as for `read_messages`.
    pub async fn of_agent(workspace_id: i64, agent_id: i64) -> laravel::Result<Self> {
        let mut channel_ids: Vec<i64> = AgentChannelParticipant::query()
            .with(AgentChannelParticipant::channel)
            .filter(AgentChannelParticipant::agent_id.eq(agent_id))
            .get()
            .await?
            .into_iter()
            .filter(|participant| participant.channel.kind == ConversationKind::Channel)
            .map(|participant| participant.channel_id)
            .collect();
        channel_ids.sort_unstable();

        Ok(Self {
            workspace_id,
            channel_ids,
        })
    }

    /// This reach without its private `Channel`s other than `current`: what an `Agent` reads when it names no channel,
    /// so the facts of a private channel reach another conversation only when the `Agent` asks for them by name.
    pub async fn without_other_private(&self, current: Option<i64>) -> laravel::Result<Self> {
        let channel_ids = Channel::query()
            .filter(Channel::id.is_in(&self.channel_ids))
            .get()
            .await?
            .into_iter()
            .filter(|channel| channel.visibility == ChannelVisibility::Public || Some(channel.id) == current)
            .map(|channel| channel.id)
            .collect();

        Ok(Self {
            workspace_id: self.workspace_id,
            channel_ids,
        })
    }

    /// The `Workspace` and the `Channel`s the `Member` sees: the public ones and the private ones it is in.
    pub async fn of_member(workspace_id: i64, member_id: i64) -> laravel::Result<Self> {
        let joined: Vec<i64> = ChannelParticipant::query()
            .filter(ChannelParticipant::member_id.eq(member_id))
            .get()
            .await?
            .into_iter()
            .map(|participant| participant.channel_id)
            .collect();
        let channel_ids = Channel::query()
            .filter(Channel::workspace_id.eq(workspace_id) & Channel::kind.eq(ConversationKind::Channel))
            .order_by(Channel::id)
            .get()
            .await?
            .into_iter()
            .filter(|channel| channel.visibility == ChannelVisibility::Public || joined.contains(&channel.id))
            .map(|channel| channel.id)
            .collect();

        Ok(Self {
            workspace_id,
            channel_ids,
        })
    }

    pub fn holds(&self, channel_id: Option<i64>) -> bool {
        channel_id.is_none_or(|id| self.channel_ids.contains(&id))
    }

    /// The ids to bind in `IN (..)`: never empty, as 0 is no `Channel`.
    fn ids(&self) -> Vec<i64> {
        let mut ids = self.channel_ids.clone();
        ids.push(0);
        ids
    }
}

#[derive(Clone, Debug, serde::Serialize, db::FromRow)]
pub struct Entry {
    pub id: i64,
    pub title: String,
    pub summary: String,
    pub channel_id: Option<i64>,
    pub channel_name: Option<String>,
    pub revision: i32,
}

impl Entry {
    /// `- [[Title]] (#scope, revision N): summary`, as the tools and the input of a `Run` list a page.
    pub fn line(&self) -> String {
        format!(
            "- [[{}]] ({}, revision {}): {}",
            self.title,
            scope_label(self.channel_name.as_deref()),
            self.revision,
            self.summary
        )
    }
}

/// The most recent pages of the `Workspace` and of `channel_id`, title and summary only.
pub async fn index(reach: &Reach, channel_id: Option<i64>) -> laravel::Result<Vec<Entry>> {
    let (workspace_id, channel_id) = (
        reach.workspace_id,
        channel_id.filter(|id| reach.holds(Some(*id))).unwrap_or(0),
    );

    db::query!(
        "SELECT p.id, p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id
         WHERE p.workspace_id = {workspace_id} AND (p.channel_id IS NULL OR p.channel_id = {channel_id})
         ORDER BY p.updated_at DESC, p.id DESC
         LIMIT {INDEX_LIMIT}"
    )
    .select_as()
    .await
}

#[derive(Debug, serde::Serialize, db::FromRow)]
pub struct Listed {
    pub id: i64,
    pub title: String,
    pub summary: String,
    pub channel_id: Option<i64>,
    pub channel_name: Option<String>,
    pub revision: i32,
    pub author: Option<String>,
    pub by_agent: bool,
    pub updated_at: Timestamp,
}

/// Every page of the reach, or of the `Workspace` and `channel_id`, by scope and title, with who wrote the current
/// revision.
pub async fn list(reach: &Reach, channel_id: Option<i64>) -> laravel::Result<Vec<Listed>> {
    let (workspace_id, ids) = (reach.workspace_id, reach.ids());
    let only = channel_id.filter(|id| reach.holds(Some(*id))).unwrap_or(-1);

    // shortcut: at most 500 pages, with no paging; page the list when a Workspace grows past that.
    db::query!(
        "SELECT p.id, p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision,
                coalesce(u.name, a.name) AS author, r.agent_id IS NOT NULL AS by_agent, p.updated_at
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id
         LEFT JOIN wiki_page_revisions r ON r.wiki_page_id = p.id AND r.revision = p.revision
         LEFT JOIN members m ON m.id = r.member_id LEFT JOIN users u ON u.id = m.user_id
         LEFT JOIN agents a ON a.id = r.agent_id
         WHERE p.workspace_id = {workspace_id}
           AND (p.channel_id IS NULL OR p.channel_id IN ({...ids}))
           AND ({only} = -1 OR p.channel_id IS NULL OR p.channel_id = {only})
         ORDER BY p.channel_id IS NOT NULL, c.name, lower(p.title)
         LIMIT 500"
    )
    .select_as()
    .await
}

/// Pages of the reach that hold the words of `query`, accents and case aside, the best first. When no page holds them
/// all, as a question in plain words ("qual o prazo de reembolso"), the pages that hold any of them, those that hold
/// the most of them first.
pub async fn search(reach: &Reach, query: &str, channel_id: Option<i64>) -> laravel::Result<Vec<Entry>> {
    let query = &query.replace('\0', "");
    let found = search_words(reach, query, channel_id, false).await?;
    if !found.is_empty() {
        return Ok(found);
    }

    search_words(reach, query, channel_id, true).await
}

async fn search_words(reach: &Reach, query: &str, channel_id: Option<i64>, any: bool) -> laravel::Result<Vec<Entry>> {
    let (workspace_id, ids) = (reach.workspace_id, reach.ids());
    let only = channel_id.unwrap_or(-1);
    let parsed = db::query!("SELECT websearch_to_tsquery('simple', regents_unaccent({query}))::text")
        .scalar::<String>()
        .await?
        .unwrap_or_default();
    let words = search_query(&parsed, any);
    if words.is_empty() {
        return Ok(vec![]);
    }

    db::query!(
        "SELECT p.id, p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id, (SELECT CAST({words} AS tsquery) AS q) w
         WHERE p.workspace_id = {workspace_id}
           AND (p.channel_id IS NULL OR p.channel_id IN ({...ids}))
           AND ({only} = -1 OR coalesce(p.channel_id, 0) = {only})
           AND p.search @@ w.q
         ORDER BY (SELECT count(*) FROM unnest(string_to_array({words}, ' | ')) t WHERE p.search @@ CAST(t AS tsquery)) DESC,
                  ts_rank(p.search, w.q) DESC, p.updated_at DESC
         LIMIT {SEARCH_LIMIT}"
    )
    .select_as()
    .await
}

/// Words a question is made of that say nothing of what it asks for, without accents.
const QUESTION_WORDS: &[&str] = &[
    "qual", "quais", "como", "quem", "onde", "quando", "para", "sobre", "uma", "umas", "uns", "com", "sem", "por",
    "que", "pelo", "pela", "isso", "isto", "esta", "este", "essa", "esse", "the", "what", "how", "where", "when",
    "which", "who", "does",
];

/// The `tsquery` of the words of `parsed` (the text of `websearch_to_tsquery`). A word of 4 letters or more is a prefix
/// with its plural ending dropped, so "alçadas" finds "alçada", "aprovações" finds "aprovação" and "canais" finds
/// "canal". `any` joins the words with OR and leaves out short words and question words, which would match nearly
/// every page (with only short words left, the longest of them); a query that excludes a word or holds a phrase keeps
/// its own operators.
/// shortcut: plural endings only, no other stemming; a `portuguese` search column would do it, with a migration.
pub fn search_query(parsed: &str, any: bool) -> String {
    let mut words = vec![];
    let mut kept = String::new();
    let mut chars = parsed.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\'' {
            kept.push(c);
            continue;
        }
        let mut word = String::new();
        while let Some(c) = chars.next() {
            if c == '\'' && chars.peek() != Some(&'\'') {
                break;
            }
            if c == '\'' {
                chars.next();
            }
            word.push(c);
        }
        kept.push_str(&lexeme(&word));
        words.push(word);
    }
    if !any || parsed.contains('!') || parsed.contains("<->") {
        return kept;
    }
    let plain: Vec<&String> = words
        .iter()
        .filter(|word| !QUESTION_WORDS.contains(&word.as_str()))
        .collect();
    let telling: Vec<&String> = plain.iter().copied().filter(|word| word.chars().count() > 3).collect();
    let longest = plain.iter().map(|word| word.chars().count()).max().unwrap_or(0);
    let chosen: Vec<&String> = match (telling.is_empty(), plain.is_empty()) {
        (false, _) => telling,
        (true, false) => plain
            .into_iter()
            .filter(|word| word.chars().count() == longest)
            .collect(),
        (true, true) => words.iter().collect(),
    };

    chosen
        .into_iter()
        .map(|word| lexeme(word))
        .collect::<Vec<_>>()
        .join(" | ")
}

fn lexeme(word: &str) -> String {
    let quoted = |text: &str| format!("'{}'", text.replace('\'', "''"));
    if word.chars().count() < 4 {
        return quoted(word);
    }

    format!("{}:*", quoted(&stem(word)))
}

/// `word` with its plural ending dropped: the prefix that a word of 4 letters or more searches for.
pub(crate) fn stem(word: &str) -> String {
    let plural = word.chars().count() >= 5;
    ["oes", "aes", "aos"]
        .iter()
        .filter(|_| plural)
        .find_map(|ending| word.strip_suffix(ending).map(|base| format!("{base}a")))
        .or_else(|| {
            ["ais", "eis", "ois"]
                .iter()
                .filter(|_| plural)
                .find_map(|ending| word.strip_suffix(ending).map(|base| format!("{base}{}", &ending[..1])))
        })
        .or_else(|| {
            word.strip_suffix('s')
                .filter(|base| base.chars().count() >= 4)
                .map(str::to_owned)
        })
        .unwrap_or_else(|| word.to_owned())
}

/// The page `title` in `channel_id`, or, with no `Channel` named, in `current`, then the `Workspace`, then another
/// `Channel` of the reach.
pub async fn find(
    reach: &Reach,
    title: &str,
    channel_id: Option<Option<i64>>,
    current: Option<i64>,
) -> laravel::Result<Option<WikiPage>> {
    let (workspace_id, ids) = (reach.workspace_id, reach.ids());
    let (exact, wanted) = match channel_id {
        Some(scope) => (true, scope.unwrap_or(0)),
        None => (false, current.unwrap_or(0)),
    };
    let id = db::query!(
        "SELECT id FROM wiki_pages
         WHERE workspace_id = {workspace_id} AND lower(title) = lower({title})
           AND (channel_id IS NULL OR channel_id IN ({...ids}))
           AND (NOT {exact} OR coalesce(channel_id, 0) = {wanted})
         ORDER BY coalesce(channel_id, 0) = {wanted} DESC, channel_id IS NULL DESC, channel_id
         LIMIT 1"
    )
    .scalar::<i64>()
    .await?;

    match id {
        Some(id) => WikiPage::find(id).await,
        None => Ok(None),
    }
}

/// The pages of the reach whose `[[Title]]` opens `page`, by the same rule as `links`.
pub async fn backlinks(reach: &Reach, page: &WikiPage) -> laravel::Result<Vec<Entry>> {
    let (workspace_id, ids, title, id) = (reach.workspace_id, reach.ids(), page.title.to_lowercase(), page.id);
    let candidates: Vec<Linking> = db::query!(
        "SELECT p.id, p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision, p.content
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id
         WHERE p.workspace_id = {workspace_id} AND p.id <> {id}
           AND (p.channel_id IS NULL OR p.channel_id IN ({...ids}))
           AND position({title} in lower(p.content)) > 0
         ORDER BY p.title
         LIMIT 500"
    )
    .select_as()
    .await?;
    let named = pages_titled(reach, std::slice::from_ref(&page.title)).await?;

    Ok(candidates
        .into_iter()
        .filter(|candidate| {
            link_titles(&candidate.content)
                .iter()
                .any(|link| link.to_lowercase() == title)
                && opened(reach, &named, candidate.channel_id).is_some_and(|(id, _)| id == page.id)
        })
        .take(SEARCH_LIMIT as usize)
        .map(|candidate| Entry {
            id: candidate.id,
            title: candidate.title,
            summary: candidate.summary,
            channel_id: candidate.channel_id,
            channel_name: candidate.channel_name,
            revision: candidate.revision,
        })
        .collect())
}

#[derive(db::FromRow)]
struct Linking {
    id: i64,
    title: String,
    summary: String,
    channel_id: Option<i64>,
    channel_name: Option<String>,
    revision: i32,
    content: String,
}

#[derive(Clone, Copy, Debug)]
pub enum Writer {
    Member(i64),
    Agent(i64),
}

pub struct Draft<'a> {
    pub title: &'a str,
    pub summary: &'a str,
    pub content: &'a str,
}

#[derive(Debug)]
pub enum WriteError {
    Invalid(&'static str),
    /// The page moved past the base revision, or a create found it already there. Nothing was written.
    Conflict(WikiPage),
    /// A rename to a title another page of the scope has. Nothing was written.
    Taken,
}

/// The field that breaks a limit, and why, in the words of the tools.
pub fn check(draft: &Draft) -> Result<(), (&'static str, &'static str)> {
    let title = draft.title.trim();
    if !title.chars().any(char::is_alphanumeric)
        || title.chars().count() > TITLE_LIMIT
        || title.contains(['[', ']', '\n', '\r', '\0'])
    {
        return Err((
            "title",
            "The title needs 1 to 120 characters, at least one letter or digit, and no [, ] or line break.",
        ));
    }
    if draft.summary.trim().is_empty()
        || draft.summary.chars().count() > SUMMARY_LIMIT
        || draft.summary.contains(['\n', '\r', '\0'])
    {
        return Err(("summary", "The summary needs 1 to 200 characters on one line."));
    }
    if draft.content.len() > CONTENT_LIMIT || draft.content.contains('\0') {
        return Err(("content", "The content holds at most 100 KB."));
    }

    Ok(())
}

/// Creates the page when `base_revision` is `None`, or updates the page of that title in the scope when it is still at
/// `base_revision`. Each accepted write adds one revision.
pub async fn write(
    workspace_id: i64,
    channel_id: Option<i64>,
    draft: &Draft<'_>,
    base_revision: Option<i32>,
    writer: Writer,
) -> laravel::Result<Result<WikiPage, WriteError>> {
    if let Err((_, reason)) = check(draft) {
        return Ok(Err(WriteError::Invalid(reason)));
    }
    let (title, summary, content, now) = (draft.title.trim(), draft.summary.trim(), draft.content, laravel::now());
    let scope = channel_id.unwrap_or(0);
    let existing = db::query!(
        "SELECT id FROM wiki_pages
         WHERE workspace_id = {workspace_id} AND coalesce(channel_id, 0) = {scope} AND lower(title) = lower({title})"
    )
    .scalar::<i64>()
    .await?;
    if let Some(base) = base_revision {
        return match existing {
            Some(id) => revise(id, draft, base, writer).await,
            None => Ok(Err(WriteError::Invalid(
                "There is no page with that title in that scope: find it with wiki_search, or create a new page with no base_revision.",
            ))),
        };
    }

    let created: Option<i64> = db::transaction(async |tx| {
        lock_title(tx, workspace_id, scope, title).await?;
        let id = db::query!(
            tx,
            "INSERT INTO wiki_pages (workspace_id, channel_id, title, summary, content, revision, created_at, updated_at)
             VALUES ({workspace_id}, {channel_id}, {title}, {summary}, {content}, 1, {now}, {now})
             ON CONFLICT (workspace_id, coalesce(channel_id, 0), lower(title)) DO NOTHING
             RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if let Some(id) = id {
            add_revision(tx, id, writer, now).await?;
        }

        Ok(id)
    })
    .await?;

    match created {
        Some(id) => written(id).await,
        None => {
            let id = db::query!(
                "SELECT id FROM wiki_pages
                 WHERE workspace_id = {workspace_id} AND coalesce(channel_id, 0) = {scope} AND lower(title) = lower({title})"
            )
            .scalar::<i64>()
            .await?
            .or(existing)
            .ok_or_else(|| laravel::Error::msg("the page that took the title is gone"))?;

            Ok(Err(WriteError::Conflict(WikiPage::find_or_fail(id).await?)))
        }
    }
}

/// Replaces the page `id` when it is still at `base_revision`. A new title renames it inside its scope.
pub async fn revise(
    id: i64,
    draft: &Draft<'_>,
    base_revision: i32,
    writer: Writer,
) -> laravel::Result<Result<WikiPage, WriteError>> {
    if let Err((_, reason)) = check(draft) {
        return Ok(Err(WriteError::Invalid(reason)));
    }
    let (title, summary, content, now) = (draft.title.trim(), draft.summary.trim(), draft.content, laravel::now());

    let outcome: Result<(), Option<()>> = db::transaction(async |tx| {
        let (workspace_id, scope) = db::query!(
            tx,
            "SELECT workspace_id, coalesce(channel_id, 0) FROM wiki_pages WHERE id = {id}"
        )
        .select_as::<(i64, i64)>()
        .await?
        .into_iter()
        .next()
        .ok_or_else(|| laravel::Error::msg("the page is gone"))?;
        lock_title(tx, workspace_id, scope, title).await?;
        let taken = db::query!(
            tx,
            "SELECT EXISTS (SELECT 1 FROM wiki_pages o JOIN wiki_pages p ON p.id = {id}
                            WHERE o.id <> p.id AND o.workspace_id = p.workspace_id
                              AND coalesce(o.channel_id, 0) = coalesce(p.channel_id, 0)
                              AND lower(o.title) = lower({title}))"
        )
        .scalar::<bool>()
        .await?
        .unwrap_or(false);
        if taken {
            return Ok(Err(None));
        }
        let updated = db::query!(
            tx,
            "UPDATE wiki_pages SET title = {title}, summary = {summary}, content = {content},
                 revision = revision + 1, updated_at = {now}
             WHERE id = {id} AND revision = {base_revision}
             RETURNING id"
        )
        .scalar::<i64>()
        .await?;
        if updated.is_none() {
            return Ok(Err(Some(())));
        }
        add_revision(tx, id, writer, now).await?;

        Ok(Ok(()))
    })
    .await?;

    match outcome {
        Ok(()) => written(id).await,
        Err(None) => Ok(Err(WriteError::Taken)),
        Err(Some(())) => Ok(Err(WriteError::Conflict(WikiPage::find_or_fail(id).await?))),
    }
}

/// Writes the summary and content of `revision` again as a new revision, under the current title.
pub async fn restore(
    page: &WikiPage,
    revision: &WikiPageRevision,
    base_revision: i32,
    writer: Writer,
) -> laravel::Result<Result<WikiPage, WriteError>> {
    let draft = Draft {
        title: &page.title,
        summary: &revision.summary,
        content: &revision.content,
    };

    revise(page.id, &draft, base_revision, writer).await
}

/// Deletes the page with its revisions when it is still at `base_revision`. `false`: it moved, nothing was deleted.
pub async fn destroy(page: &WikiPage, base_revision: i32) -> laravel::Result<bool> {
    let id = page.id;
    let deleted = db::query!("DELETE FROM wiki_pages WHERE id = {id} AND revision = {base_revision} RETURNING id")
        .scalar::<i64>()
        .await?
        .is_some();
    if deleted {
        announce(page, true).await?;
    }

    Ok(deleted)
}

/// Holds the title in its scope until the transaction ends, so two writes of one title never race to the unique index.
async fn lock_title(
    tx: &mut db::AnyTransaction<'_>,
    workspace_id: i64,
    scope: i64,
    title: &str,
) -> laravel::Result<()> {
    let key = format!("wiki:{workspace_id}:{scope}:{}", title.to_lowercase());
    db::query!(tx, "SELECT pg_advisory_xact_lock(hashtext({key}))::text")
        .scalar::<String>()
        .await?;

    Ok(())
}

async fn add_revision(
    tx: &mut db::AnyTransaction<'_>,
    id: i64,
    writer: Writer,
    now: ZonedDateTime,
) -> laravel::Result<()> {
    let (member_id, agent_id) = match writer {
        Writer::Member(id) => (Some(id), None),
        Writer::Agent(id) => (None, Some(id)),
    };
    db::query!(
        tx,
        "INSERT INTO wiki_page_revisions (wiki_page_id, revision, title, summary, content, member_id, agent_id, created_at)
         SELECT id, revision, title, summary, content, {member_id}, {agent_id}, {now} FROM wiki_pages WHERE id = {id}"
    )
    .insert()
    .await?;

    Ok(())
}

async fn written(id: i64) -> laravel::Result<Result<WikiPage, WriteError>> {
    let page = WikiPage::find_or_fail(id).await?;
    announce(&page, false).await?;

    Ok(Ok(page))
}

/// Tells the open tabs that may see the page that it changed: its summary, never a `Message`.
async fn announce(page: &WikiPage, deleted: bool) -> laravel::Result<()> {
    let recipient_user_ids = match page.channel_id {
        Some(id) if Channel::find_or_fail(id).await?.visibility == ChannelVisibility::Private => {
            recipient_user_ids(id).await?
        }
        _ => Member::query()
            .filter(Member::workspace_id.eq(page.workspace_id) & Member::removed_at.is_null())
            .get()
            .await?
            .into_iter()
            .map(|member| member.user_id)
            .collect(),
    };

    WikiUpdated {
        workspace_id: page.workspace_id,
        page_id: page.id,
        channel_id: page.channel_id,
        title: page.title.clone(),
        summary: page.summary.clone(),
        revision: page.revision,
        deleted,
        recipient_user_ids,
    }
    .dispatch()
    .await
}

#[derive(Debug, serde::Serialize)]
pub struct Link {
    pub title: String,
    /// The page the link opens: in its `Channel` first, then in the `Workspace`.
    pub id: Option<i64>,
    /// With no such page, one of the same title in another `Channel` of the reach, so the reader isn't sent to create
    /// a copy of a page they can already see.
    pub elsewhere: Option<Elsewhere>,
}

#[derive(Debug, serde::Serialize)]
pub struct Elsewhere {
    pub id: i64,
    pub channel_name: String,
}

/// The `[[Title]]` links of `content`, each with the page it opens, case aside. One query, however many links.
pub async fn links(reach: &Reach, content: &str, channel_id: Option<i64>) -> laravel::Result<Vec<Link>> {
    let mut titles: Vec<String> = Vec::new();
    for title in link_titles(content) {
        if !titles.iter().any(|seen| seen.to_lowercase() == title.to_lowercase()) {
            titles.push(title);
        }
    }
    let pages = pages_titled(reach, &titles).await?;

    Ok(titles
        .into_iter()
        .map(|title| {
            let key = title.to_lowercase();
            let named: Vec<Entry> = pages
                .iter()
                .filter(|page| page.title.to_lowercase() == key)
                .map(Entry::clone)
                .collect();
            let (id, elsewhere) = match opened(reach, &named, channel_id) {
                Some((id, None)) => (Some(id), None),
                Some((id, Some(channel_name))) => (None, Some(Elsewhere { id, channel_name })),
                None => (None, None),
            };

            Link { title, id, elsewhere }
        })
        .collect())
}

/// The page a link to one title opens from `channel_id`, among `named` (the pages of the reach with that title): the
/// one of that `Channel`, then the one of the `Workspace`, then, with the name of its `Channel`, the one of another
/// `Channel`.
fn opened(reach: &Reach, named: &[Entry], channel_id: Option<i64>) -> Option<(i64, Option<String>)> {
    let channel_id = channel_id.filter(|id| reach.holds(Some(*id)));
    [channel_id, None]
        .iter()
        .find_map(|scope| named.iter().find(|page| page.channel_id == *scope))
        .map(|page| (page.id, None))
        .or_else(|| {
            named
                .iter()
                .filter(|page| page.channel_id.is_some())
                .min_by_key(|page| page.channel_id)
                .map(|page| (page.id, Some(page.channel_name.clone().unwrap_or_default())))
        })
}

/// The pages of the reach with one of `titles`, case aside.
async fn pages_titled(reach: &Reach, titles: &[String]) -> laravel::Result<Vec<Entry>> {
    if titles.is_empty() {
        return Ok(Vec::new());
    }
    let (workspace_id, ids) = (reach.workspace_id, reach.ids());
    let lowered: Vec<String> = titles.iter().map(|title| title.to_lowercase()).collect();

    db::query!(
        "SELECT p.id, p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id
         WHERE p.workspace_id = {workspace_id}
           AND (p.channel_id IS NULL OR p.channel_id IN ({...ids}))
           AND lower(p.title) IN ({...lowered})"
    )
    .select_as()
    .await
}

/// The titles between `[[` and `]]`, as written, outside code blocks and code spans.
pub fn link_titles(content: &str) -> Vec<String> {
    let mut fenced = false;
    let mut prose = String::new();
    for line in content.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            fenced = !fenced;
        } else if !fenced {
            line.split('`').step_by(2).for_each(|part| prose.push_str(part));
            prose.push('\n');
        }
    }

    prose
        .split("[[")
        .skip(1)
        .filter_map(|rest| rest.split_once("]]").map(|(title, _)| title.trim()))
        .filter(|title| !title.is_empty() && !title.contains(['[', ']', '\n']) && title.chars().count() <= TITLE_LIMIT)
        .map(str::to_owned)
        .collect()
}

#[derive(Debug, serde::Serialize, db::FromRow)]
pub struct RevisionEntry {
    pub revision: i32,
    pub title: String,
    pub summary: String,
    pub author: Option<String>,
    pub by_agent: bool,
    pub created_at: Timestamp,
}

/// The 100 latest revisions of the page, the newest first, with who wrote each.
pub async fn revisions(page: &WikiPage) -> laravel::Result<Vec<RevisionEntry>> {
    latest_revisions(page, 100).await
}

/// The current revision of the page, with who wrote it.
pub async fn current_revision(page: &WikiPage) -> laravel::Result<Option<RevisionEntry>> {
    Ok(latest_revisions(page, 1).await?.pop())
}

async fn latest_revisions(page: &WikiPage, limit: i64) -> laravel::Result<Vec<RevisionEntry>> {
    let id = page.id;

    db::query!(
        "SELECT r.revision, r.title, r.summary, coalesce(u.name, a.name) AS author, r.agent_id IS NOT NULL AS by_agent,
                r.created_at
         FROM wiki_page_revisions r
         LEFT JOIN members m ON m.id = r.member_id LEFT JOIN users u ON u.id = m.user_id
         LEFT JOIN agents a ON a.id = r.agent_id
         WHERE r.wiki_page_id = {id}
         ORDER BY r.revision DESC
         LIMIT {limit}"
    )
    .select_as()
    .await
}

/// `#name` of a `Channel` scope, or `workspace`.
pub fn scope_label(channel_name: Option<&str>) -> String {
    channel_name.map_or_else(|| "workspace".to_owned(), |name| format!("#{name}"))
}

/// The `Channel` of the reach called `name` (with or without `#`); `workspace` names the `Workspace`.
pub async fn scope_named(reach: &Reach, name: &str) -> laravel::Result<Option<Option<i64>>> {
    let name = name.trim().trim_start_matches('#');
    if name.eq_ignore_ascii_case("workspace") {
        return Ok(Some(None));
    }
    let ids = reach.ids();
    let found = Channel::query()
        .filter(Channel::name.eq(name) & Channel::id.is_in(&ids))
        .first()
        .await?;

    Ok(found.map(|channel| Some(channel.id)))
}
