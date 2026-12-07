use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use regents_protocol::channel::is_secret_name;

use crate::http::current_member::CurrentMember;
use crate::models::{Agent, AgentSecret};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreSecret {
    #[validate(required.message("Dê um nome à variável."), max_length(64))]
    pub name: String,
    #[validate(required.message("Informe o valor."), max_length(8_000))]
    pub value: String,
}

/// Writes the secret, or replaces the value of one with the same name.
pub async fn store(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<StoreSecret>,
) -> laravel::Result<Redirect> {
    let agent = managed(&current, id).await?;
    let valid = form
        .name
        .starts_with(|first: char| first.is_ascii_uppercase() || first == '_')
        && form
            .name
            .bytes()
            .all(|byte| byte.is_ascii_uppercase() || byte.is_ascii_digit() || byte == b'_');
    let refusal = match () {
        () if !valid => Some(("name", "Use maiúsculas, números e _, sem começar com número.")),
        () if !is_secret_name(&form.name) => Some((
            "name",
            "Use o nome de uma credencial: termina em _TOKEN, _KEY, _KEY_ID, _SECRET, _PASSWORD ou _PAT, ou é \
             DATABASE_URL ou REDIS_URL. Os nomes da CLI (ANTHROPIC_, CLAUDE) são reservados.",
        )),
        () if form.value.contains('\0') => Some(("value", "O valor tem um caractere inválido.")),
        () => None,
    };
    if let Some((field, message)) = refusal {
        return Err(InvalidInput::new().with(field, message.to_owned()).into());
    }

    let known = AgentSecret::query()
        .filter(AgentSecret::agent_id.eq(agent.id) & AgentSecret::name.eq(form.name.as_str()))
        .first()
        .await?;
    match known {
        Some(mut secret) => {
            update!(secret {
                value: form.value.as_str()
            })
            .await?
        }
        None => {
            create!(AgentSecret {
                agent_id: agent.id,
                name: form.name.as_str(),
                value: form.value.as_str(),
            })
            .await?;
        }
    }

    Ok(redirect(&current, &agent))
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, agent_id, secret_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    let agent = managed(&current, agent_id).await?;
    AgentSecret::query()
        .filter(AgentSecret::id.eq(secret_id) & AgentSecret::agent_id.eq(agent.id))
        .delete()
        .await?;

    Ok(redirect(&current, &agent))
}

async fn managed(current: &CurrentMember, id: i64) -> laravel::Result<Agent> {
    let agent = current.agent(id).await?;
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;

    Ok(agent)
}

fn redirect(current: &CurrentMember, agent: &Agent) -> Redirect {
    Redirect::to(format!("/workspaces/{}/agents/{}", current.workspace.id, agent.id))
}
