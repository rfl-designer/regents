use laravel::prelude::*;

use crate::actions::agent_memory;
use crate::actions::wiki::Writer;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::agent_memories::{managed, outcome};
use crate::models::{AgentMemory, AgentMemoryRevision};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreRestoration {
    #[validate(required.message("Escolha uma revisão da lista."), invalid = "Escolha uma revisão da lista.")]
    pub revision: i32,
    #[validate(required.message("Recarregue a página e grave de novo."), invalid = "Recarregue a página e grave de novo.")]
    pub base_revision: i32,
}

/// Writes an old revision of the memory again as the newest one.
pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreRestoration>,
) -> laravel::Result<Redirect> {
    let agent = managed(&current, id).await?;
    let memory = AgentMemory::query()
        .filter(AgentMemory::agent_id.eq(agent.id))
        .first()
        .await?
        .or_abort(404)?;
    let revision = AgentMemoryRevision::query()
        .filter(AgentMemoryRevision::agent_memory_id.eq(memory.id) & AgentMemoryRevision::revision.eq(form.revision))
        .first()
        .await?
        .or_abort(404)?;
    let written = agent_memory::write(
        agent.id,
        &revision.content,
        form.base_revision,
        Writer::Member(current.member.id),
    )
    .await?;

    outcome(&current, &agent, written, |memory| {
        format!("Revisão {} restaurada como revisão {}.", form.revision, memory.revision)
    })
}
