use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::agents::{AgentError, MaestroBinding, bind_maestro};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::agents::{field_of, trimmed};
use crate::models::AgentCli;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreBinding {
    pub device_grant_id: i64,
    pub root: String,
    pub cli: AgentCli,
    pub model: Option<String>,
}

/// Binds the `Maestro` to a `DeviceGrant` of the `Workspace`. Only an `Owner` or `Admin` does it.
pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreBinding>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let agent = current.agent(id).await?;
    laravel::abort_unless(agent.is_maestro, 404)?;
    let grant = current.active_grant(form.device_grant_id).await?;
    let binding = MaestroBinding {
        device_grant_id: grant.id,
        root: form.root,
        cli: form.cli,
        model: trimmed(form.model),
    };

    match bind_maestro(&current.user, &agent, binding).await {
        Ok((_, lowered)) => {
            if let Some(level) = lowered {
                inertia::flash(
                    "notice",
                    format!(
                        "O AutonomyLevel do maestro desceu para {} por causa do limite do DeviceGrant.",
                        level.label()
                    ),
                )?;
            }
            Ok(Redirect::to(format!(
                "/workspaces/{}/agents/{}",
                current.workspace.id, agent.id
            )))
        }
        Err(AgentError::Database(error)) => Err(error),
        Err(AgentError::GrantUnavailable) => Err(InvalidInput::new()
            .with("device_grant_id", AgentError::GrantUnavailable.to_string())
            .into()),
        Err(refusal) => Err(InvalidInput::new().with(field_of(&refusal), refusal.to_string()).into()),
    }
}
