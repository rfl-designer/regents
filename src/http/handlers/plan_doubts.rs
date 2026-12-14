use laravel::prelude::*;

use crate::actions::interactive_plans::{ask_doubt, node_of};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::interactive_plans::respond;
use crate::http::handlers::tasks::task_of;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreDoubt {
    #[validate(required.message("Escreva a Dúvida."), max_length(8_000).message("A Dúvida tem até 8000 caracteres."))]
    pub text: String,
}

/// A `Dúvida` on a node: the `Agent` answers it in a `Run` that starts now.
pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id, node_id)): Params<(i64, i64, i64, i64)>,
    Valid(form): Valid<StoreDoubt>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;
    let node = node_of(&task, node_id).await?.or_abort(404)?;
    if form.text.trim().is_empty() || form.text.contains('\0') {
        return Err(laravel::validation::InvalidInput::new()
            .with("text", "Escreva a Dúvida.".to_owned())
            .into());
    }

    respond(&task, ask_doubt(&current.member, &task, node.id, &form.text).await).await
}
