use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::agent_instructions::{self, InstructionsError};
use crate::actions::maestro::DEFAULT_INSTRUCTIONS;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::agent_memories::managed;

#[laravel::input]
#[validate(authenticated)]
pub struct RestoreDefault {
    #[validate(required.message("Recarregue a página e grave de novo."), invalid = "Recarregue a página e grave de novo.")]
    pub base_revision: i32,
}

/// "Voltar ao padrão": the default instructions of the `Maestro` as a new revision, through the same write as an edit.
pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<RestoreDefault>,
) -> laravel::Result<Redirect> {
    let agent = managed(&current, id).await?;
    laravel::abort_unless(agent.is_maestro, 404)?;

    match agent_instructions::write(&current.user, &agent, DEFAULT_INSTRUCTIONS, form.base_revision).await? {
        Ok(revision) => {
            inertia::flash("notice", format!("Instruções gravadas na revisão {revision}."))?;
            Ok(Redirect::to(format!(
                "/workspaces/{}/agents/{}",
                current.workspace.id, agent.id
            )))
        }
        // The default text fits the limit: only a change in the meantime refuses it.
        Err(InstructionsError::TooLong(_)) => Err(laravel::Error::msg("the default instructions are over the limit")),
        Err(InstructionsError::Conflict { revision, .. }) => Err(InvalidInput::new()
            .with(
                "base_revision",
                format!(
                    "As instruções mudaram enquanto você editava: agora estão na revisão {revision}. Nada foi gravado."
                ),
            )
            .into()),
    }
}
