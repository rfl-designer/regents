use laravel::prelude::*;
use serde_json::{Value, json};

use crate::http::current_member::CurrentMember;
use crate::http::handlers::agent_memories::managed;
use crate::models::{AgentMemory, AgentMemoryRevision};

/// The whole text of one revision of the memory, so it can be read before a restore.
pub async fn show(
    current: CurrentMember,
    Params((_, id, revision)): Params<(i64, i64, i32)>,
) -> laravel::Result<Json<Value>> {
    let agent = managed(&current, id).await?;
    let memory = AgentMemory::query()
        .filter(AgentMemory::agent_id.eq(agent.id))
        .first()
        .await?
        .or_abort(404)?;
    let revision = AgentMemoryRevision::query()
        .filter(AgentMemoryRevision::agent_memory_id.eq(memory.id) & AgentMemoryRevision::revision.eq(revision))
        .first()
        .await?
        .or_abort(404)?;

    Ok(Json(
        json!({ "revision": revision.revision, "content": revision.content }),
    ))
}
