use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::agent_memory::{self, MEMORY_LIMIT, MemoryError};
use crate::actions::wiki::Writer;
use crate::http::current_member::CurrentMember;
use crate::models::{Agent, AgentMemory};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMemory {
    pub content: Option<String>,
    #[validate(required.message("Recarregue a página e grave de novo."), invalid = "Recarregue a página e grave de novo.")]
    pub base_revision: i32,
}

/// An `Owner` or `Admin` replaces the whole memory of the `Agent`.
pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateMemory>,
) -> laravel::Result<Redirect> {
    let agent = managed(&current, id).await?;
    let content = form.content.unwrap_or_default();

    outcome(
        &current,
        &agent,
        agent_memory::write(
            agent.id,
            &content,
            form.base_revision,
            Writer::Member(current.member.id),
        )
        .await?,
        |memory| format!("Memória gravada na revisão {}.", memory.revision),
    )
}

pub async fn managed(current: &CurrentMember, id: i64) -> laravel::Result<Agent> {
    let agent = current.agent(id).await?;
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;

    Ok(agent)
}

pub fn outcome(
    current: &CurrentMember,
    agent: &Agent,
    result: Result<AgentMemory, MemoryError>,
    notice: impl FnOnce(&AgentMemory) -> String,
) -> laravel::Result<Redirect> {
    match result {
        Ok(memory) => {
            inertia::flash("notice", notice(&memory))?;
            Ok(Redirect::to(format!(
                "/workspaces/{}/agents/{}",
                current.workspace.id, agent.id
            )))
        }
        Err(MemoryError::TooLong(bytes)) => Err(InvalidInput::new()
            .with(
                "content",
                format!("A memória tem {bytes} bytes e o teto é {MEMORY_LIMIT}. Condense o texto: nada foi gravado."),
            )
            .into()),
        Err(MemoryError::Conflict(current)) => Err(InvalidInput::new()
            .with(
                "base_revision",
                format!(
                    "A memória mudou enquanto você editava: agora está na revisão {}. Nada foi gravado.",
                    current.map_or(0, |memory| memory.revision)
                ),
            )
            .into()),
    }
}
