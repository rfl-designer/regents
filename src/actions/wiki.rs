//! The `Wiki`: search, read and write of `WikiPage`s inside the reach of whoever asks.

use laravel::db;

use crate::models::{AgentChannelParticipant, Channel, ConversationKind, WikiPage};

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

#[derive(Debug, db::FromRow)]
pub struct Entry {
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
        "SELECT p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id
         WHERE p.workspace_id = {workspace_id} AND (p.channel_id IS NULL OR p.channel_id = {channel_id})
         ORDER BY p.updated_at DESC, p.id DESC
         LIMIT {INDEX_LIMIT}"
    )
    .select_as()
    .await
}

/// Pages of the reach that hold the words of `query`, accents and case aside, the best first.
pub async fn search(reach: &Reach, query: &str, channel_id: Option<i64>) -> laravel::Result<Vec<Entry>> {
    let (workspace_id, ids) = (reach.workspace_id, reach.ids());
    let only = channel_id.unwrap_or(-1);

    db::query!(
        "SELECT p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id,
              websearch_to_tsquery('simple', regents_unaccent({query})) q
         WHERE p.workspace_id = {workspace_id}
           AND (p.channel_id IS NULL OR p.channel_id IN ({...ids}))
           AND ({only} = -1 OR coalesce(p.channel_id, 0) = {only})
           AND p.search @@ q
         ORDER BY ts_rank(p.search, q) DESC, p.updated_at DESC
         LIMIT {SEARCH_LIMIT}"
    )
    .select_as()
    .await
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

/// Titles of the pages of the reach that link to `page` with `[[Title]]`.
pub async fn backlinks(reach: &Reach, page: &WikiPage) -> laravel::Result<Vec<Entry>> {
    let (workspace_id, ids, link, id) = (
        reach.workspace_id,
        reach.ids(),
        format!("[[{}]]", page.title.to_lowercase()),
        page.id,
    );

    db::query!(
        "SELECT p.title, p.summary, p.channel_id, c.name AS channel_name, p.revision
         FROM wiki_pages p LEFT JOIN channels c ON c.id = p.channel_id
         WHERE p.workspace_id = {workspace_id} AND p.id <> {id}
           AND (p.channel_id IS NULL OR p.channel_id IN ({...ids}))
           AND position({link} in lower(p.content)) > 0
         ORDER BY p.title
         LIMIT {SEARCH_LIMIT}"
    )
    .select_as()
    .await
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
}

pub fn check(draft: &Draft) -> Result<(), &'static str> {
    let title = draft.title.trim();
    if title.is_empty() || title.chars().count() > TITLE_LIMIT || title.contains(['[', ']', '\n', '\r', '\0']) {
        return Err("The title needs 1 to 120 characters, with no [, ] or line break.");
    }
    if draft.summary.trim().is_empty()
        || draft.summary.chars().count() > SUMMARY_LIMIT
        || draft.summary.contains(['\n', '\r', '\0'])
    {
        return Err("The summary needs 1 to 200 characters on one line.");
    }
    if draft.content.len() > CONTENT_LIMIT || draft.content.contains('\0') {
        return Err("The content holds at most 100 KB.");
    }

    Ok(())
}

/// Creates the page when `base_revision` is `None`, or updates it when it is still at `base_revision`. Each accepted
/// write adds one revision.
pub async fn write(
    workspace_id: i64,
    channel_id: Option<i64>,
    draft: &Draft<'_>,
    base_revision: Option<i32>,
    writer: Writer,
) -> laravel::Result<Result<WikiPage, WriteError>> {
    if let Err(reason) = check(draft) {
        return Ok(Err(WriteError::Invalid(reason)));
    }
    let (title, summary, content, now) = (draft.title.trim(), draft.summary.trim(), draft.content, laravel::now());
    let (member_id, agent_id) = match writer {
        Writer::Member(id) => (Some(id), None),
        Writer::Agent(id) => (None, Some(id)),
    };
    let scope = channel_id.unwrap_or(0);

    let outcome: Result<i64, Option<i64>> = db::transaction(async |tx| {
        let written = match base_revision {
            None => {
                db::query!(
                    tx,
                    "INSERT INTO wiki_pages (workspace_id, channel_id, title, summary, content, revision, created_at, updated_at)
                     VALUES ({workspace_id}, {channel_id}, {title}, {summary}, {content}, 1, {now}, {now})
                     ON CONFLICT (workspace_id, coalesce(channel_id, 0), lower(title)) DO NOTHING
                     RETURNING id"
                )
                .scalar::<i64>()
                .await?
            }
            Some(base) => {
                db::query!(
                    tx,
                    "UPDATE wiki_pages SET title = {title}, summary = {summary}, content = {content},
                         revision = revision + 1, updated_at = {now}
                     WHERE workspace_id = {workspace_id} AND coalesce(channel_id, 0) = {scope}
                       AND lower(title) = lower({title}) AND revision = {base}
                     RETURNING id"
                )
                .scalar::<i64>()
                .await?
            }
        };
        let Some(id) = written else {
            let current = db::query!(
                tx,
                "SELECT id FROM wiki_pages
                 WHERE workspace_id = {workspace_id} AND coalesce(channel_id, 0) = {scope} AND lower(title) = lower({title})"
            )
            .scalar::<i64>()
            .await?;
            return Ok(Err(current));
        };
        db::query!(
            tx,
            "INSERT INTO wiki_page_revisions (wiki_page_id, revision, title, summary, content, member_id, agent_id, created_at)
             SELECT id, revision, title, summary, content, {member_id}, {agent_id}, {now} FROM wiki_pages WHERE id = {id}"
        )
        .insert()
        .await?;

        Ok(Ok(id))
    })
    .await?;

    Ok(match outcome {
        Ok(id) => Ok(WikiPage::find_or_fail(id).await?),
        Err(Some(id)) => Err(WriteError::Conflict(WikiPage::find_or_fail(id).await?)),
        Err(None) => Err(WriteError::Invalid(
            "There is no page with that title here: create it with no base revision.",
        )),
    })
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
