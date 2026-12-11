//! The `AgentInstructions`: what an `Owner` or `Admin` tells an `Agent` about who it is and how it works.

use laravel::db;
use laravel::model::update;

use crate::actions::agents::audited_fields;
use crate::actions::audit_events::{self, Subject};
use crate::models::{Agent, AuditAction, AuditSubject, User};

pub const INSTRUCTIONS_LIMIT: usize = 8 * 1024;

#[derive(Debug)]
pub enum InstructionsError {
    /// Over `INSTRUCTIONS_LIMIT` bytes. Nothing was written.
    TooLong(usize),
    /// The instructions moved past the base revision. Nothing was written; these are the current ones.
    Conflict { text: Option<String>, revision: i32 },
}

/// The text as it is stored, or its size in bytes when it is over the limit. An empty text is no instructions.
pub(crate) fn checked(text: &str) -> Result<Option<String>, usize> {
    let text = text.replace('\0', "");
    let text = text.trim();
    if text.len() > INSTRUCTIONS_LIMIT {
        return Err(text.len());
    }

    Ok((!text.is_empty()).then(|| text.to_owned()))
}

/// Replaces the instructions when they are still at `base_revision`, and returns the current revision. The text that is
/// already stored is accepted with any base and writes nothing, so a double click is no conflict.
pub async fn write(
    actor: &User,
    agent: &Agent,
    text: &str,
    base_revision: i32,
) -> laravel::Result<Result<i32, InstructionsError>> {
    let text = match checked(text) {
        Ok(text) => text,
        Err(bytes) => return Ok(Err(InstructionsError::TooLong(bytes))),
    };

    db::transaction(async |_| {
        let mut current = Agent::query()
            .filter(Agent::id.eq(agent.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        if current.instructions == text {
            return Ok(Ok(current.instructions_revision));
        }
        if current.instructions_revision != base_revision {
            return Ok(Err(InstructionsError::Conflict {
                text: current.instructions,
                revision: current.instructions_revision,
            }));
        }

        let before = audited_fields(&current);
        let revision = current.instructions_revision + 1;
        update!(current {
            instructions: text.clone(),
            instructions_revision: revision,
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(current.workspace_id),
                AuditSubject::Agent,
                current.id,
                &current.name,
            ),
            AuditAction::Updated,
            before,
            audited_fields(&current),
        )
        .await?;

        Ok(Ok(revision))
    })
    .await
}
