use laravel::model::model;
use laravel::time::Timestamp;

/// A flat Markdown page of a `Workspace` (no `channel_id`) or of one `Channel`.
#[model]
pub struct WikiPage {
    pub id: i64,
    pub workspace_id: i64,
    pub channel_id: Option<i64>,
    pub title: String,
    /// One line, for the index.
    pub summary: String,
    pub content: String,
    #[default]
    pub revision: i32,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

/// The whole page as one accepted write left it. Exactly one of `member_id` and `agent_id` wrote it.
#[model]
pub struct WikiPageRevision {
    pub id: i64,
    pub wiki_page_id: i64,
    pub revision: i32,
    pub title: String,
    pub summary: String,
    pub content: String,
    pub member_id: Option<i64>,
    pub agent_id: Option<i64>,
    pub created_at: Timestamp,
}
