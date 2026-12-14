use laravel::prelude::*;

use crate::actions::interactive_plans::{confirm_close, continue_interview};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::interactive_plans::respond;
use crate::http::handlers::tasks::task_of;

#[laravel::input]
#[validate(authenticated)]
pub struct DestroyClosing {
    #[validate(max_length(8_000).message("O texto tem até 8000 caracteres."))]
    pub text: Option<String>,
}

/// "Confirmar fim" of the end the `Agent` proposed.
pub async fn store(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;

    respond(&task, confirm_close(&current.member, &task).await).await
}

/// "Continuar entrevista": the end is called off and the `Quadro` opens again.
pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<DestroyClosing>,
) -> laravel::Result<Response> {
    let (_, task) = task_of(&current, channel_id, id).await?;
    let text = form.text.map(|text| text.replace('\0', ""));

    respond(&task, continue_interview(&current.member, &task, text.as_deref()).await).await
}
