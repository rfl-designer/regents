//! The `AgentMemory`: one document per `Agent`, written by the `Agent` itself or by an `Owner`/`Admin`.

use laravel::db;

use crate::actions::wiki::Writer;
use crate::models::AgentMemory;

pub const MEMORY_LIMIT: usize = 16 * 1024;

#[derive(Debug)]
pub enum MemoryError {
    /// Over `MEMORY_LIMIT` bytes. Nothing was written.
    TooLong(usize),
    /// The memory moved past the base revision. Nothing was written; this is the current one (`None` when empty).
    Conflict(Option<AgentMemory>),
}

pub async fn of(agent_id: i64) -> laravel::Result<Option<AgentMemory>> {
    AgentMemory::query()
        .filter(AgentMemory::agent_id.eq(agent_id))
        .first()
        .await
}

/// The revision of the memory of `agent_id`; 0 while it was never written.
pub async fn revision(agent_id: i64) -> laravel::Result<i32> {
    Ok(of(agent_id).await?.map_or(0, |memory| memory.revision))
}

/// Replaces the memory when it is still at `base_revision` (0 for one never written). Each accepted write adds one
/// revision.
pub async fn write(
    agent_id: i64,
    content: &str,
    base_revision: i32,
    writer: Writer,
) -> laravel::Result<Result<AgentMemory, MemoryError>> {
    if content.len() > MEMORY_LIMIT {
        return Ok(Err(MemoryError::TooLong(content.len())));
    }
    let content = content.replace('\0', "");
    let (member_id, writer_agent_id) = match writer {
        Writer::Member(id) => (Some(id), None),
        Writer::Agent(id) => (None, Some(id)),
    };
    let now = laravel::now();

    let written: Option<i64> = db::transaction(async |tx| {
        let id = if base_revision == 0 {
            db::query!(
                tx,
                "INSERT INTO agent_memories (agent_id, content, revision, created_at, updated_at)
                 VALUES ({agent_id}, {content}, 1, {now}, {now})
                 ON CONFLICT (agent_id) DO NOTHING
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?
        } else {
            db::query!(
                tx,
                "UPDATE agent_memories SET content = {content}, revision = revision + 1, updated_at = {now}
                 WHERE agent_id = {agent_id} AND revision = {base_revision}
                 RETURNING id"
            )
            .scalar::<i64>()
            .await?
        };
        let Some(id) = id else {
            return Ok(None);
        };
        db::query!(
            tx,
            "INSERT INTO agent_memory_revisions (agent_memory_id, revision, content, member_id, agent_id, created_at)
             SELECT id, revision, content, {member_id}, {writer_agent_id}, {now} FROM agent_memories WHERE id = {id}"
        )
        .insert()
        .await?;

        Ok(Some(id))
    })
    .await?;

    Ok(match written {
        Some(id) => Ok(AgentMemory::find_or_fail(id).await?),
        None => Err(MemoryError::Conflict(of(agent_id).await?)),
    })
}

#[derive(Debug, serde::Serialize, db::FromRow)]
pub struct MemoryRevisionEntry {
    pub revision: i32,
    pub content: String,
    pub author: Option<String>,
    pub by_agent: bool,
    pub created_at: laravel::time::Timestamp,
}

/// The 20 latest revisions of the memory of `agent_id`, the newest first, with who wrote each and the start of the
/// text: the screen shows a preview, and a restore reads the whole revision.
pub async fn revisions(agent_id: i64) -> laravel::Result<Vec<MemoryRevisionEntry>> {
    db::query!(
        "SELECT r.revision, left(r.content, 600) AS content, coalesce(u.name, a.name) AS author, r.agent_id IS NOT NULL AS by_agent,
                r.created_at
         FROM agent_memory_revisions r JOIN agent_memories mem ON mem.id = r.agent_memory_id
         LEFT JOIN members m ON m.id = r.member_id LEFT JOIN users u ON u.id = m.user_id
         LEFT JOIN agents a ON a.id = r.agent_id
         WHERE mem.agent_id = {agent_id}
         ORDER BY r.revision DESC
         LIMIT 20"
    )
    .select_as()
    .await
}
