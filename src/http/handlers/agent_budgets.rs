use laravel::inertia;
use laravel::model::update;
use laravel::prelude::*;

use crate::actions::runs;
use crate::http::current_member::CurrentMember;
use crate::models::{BudgetWindow, DeviceGrant};

/// The ceiling and window of a `Budget`; no ceiling clears it.
#[laravel::input]
#[validate(authenticated)]
pub struct UpdateBudget {
    #[validate(between(1_000, 1_000_000_000).message("O teto vai de 1.000 a 1.000.000.000 tokens."), invalid = "O teto vai de 1.000 a 1.000.000.000 tokens.")]
    pub budget_tokens: Option<i64>,
    #[validate(required_with(budget_tokens).message("Escolha a janela do Budget."), invalid = "Escolha a janela do Budget.")]
    pub budget_window: Option<BudgetWindow>,
}

impl UpdateBudget {
    /// The pair to store: a window without a ceiling means no `Budget`.
    pub fn stored(self) -> (Option<i64>, Option<BudgetWindow>) {
        match self.budget_tokens {
            Some(tokens) => (Some(tokens), self.budget_window),
            None => (None, None),
        }
    }
}

/// An `Owner` or `Admin` sets the `Budget` of the `Agent`.
pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateBudget>,
) -> laravel::Result<Redirect> {
    let mut agent = current.agent(id).await?;
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let (budget_tokens, budget_window) = form.stored();
    update!(agent {
        budget_tokens: budget_tokens,
        budget_window: budget_window,
    })
    .await?;
    // A ceiling lowered under the consumption stops the `Queued` `Run`s now.
    runs::dispatch(DeviceGrant::find_or_fail(agent.device_grant_id).await?.device_id).await?;

    inertia::flash("notice", "Budget gravado.")?;
    Ok(Redirect::to(format!(
        "/workspaces/{}/agents/{}",
        current.workspace.id, agent.id
    )))
}
