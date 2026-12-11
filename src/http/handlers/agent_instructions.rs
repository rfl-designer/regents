use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::agent_instructions::{self, INSTRUCTIONS_LIMIT, InstructionsError};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::agent_memories::managed;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateInstructions {
    pub content: Option<String>,
    #[validate(required.message("Recarregue a página e grave de novo."), invalid = "Recarregue a página e grave de novo.")]
    pub base_revision: i32,
}

/// An `Owner` or `Admin` replaces the whole instructions of the `Agent`. No text removes them.
pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateInstructions>,
) -> laravel::Result<Redirect> {
    let agent = managed(&current, id).await?;
    let content = form.content.unwrap_or_default();

    match agent_instructions::write(&current.user, &agent, &content, form.base_revision).await? {
        Ok(revision) => {
            inertia::flash("notice", format!("Instruções gravadas na revisão {revision}."))?;
            Ok(Redirect::to(format!(
                "/workspaces/{}/agents/{}",
                current.workspace.id, agent.id
            )))
        }
        Err(InstructionsError::TooLong(bytes)) => Err(InvalidInput::new()
            .with(
                "content",
                format!("As instruções têm {bytes} bytes e o limite é {INSTRUCTIONS_LIMIT}. Nada foi gravado."),
            )
            .into()),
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
