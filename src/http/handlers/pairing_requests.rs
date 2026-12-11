use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::actions::devices::{PairingError, approve_pairing, pending_pairing};
use crate::http::handlers::device_approvals::throttle;
use crate::models::User;
use crate::support::tokens::format_user_code;

/// "Conferir", inside the guide: the same answer as `/devices/pair/{code}`, without leaving the conversation.
pub async fn show(Authenticated(user): Authenticated<User>, Params(code): Params<String>) -> laravel::Result<Response> {
    throttle(&user).await?;
    let request = pending_pairing(&code).await.map_err(refused)?;

    Ok(Json(json!({
        "hostname": request.hostname,
        "platform": request.platform,
        "user_code": format_user_code(&request.user_code),
    }))
    .into_response())
}

pub async fn update(
    Authenticated(user): Authenticated<User>,
    Params(code): Params<String>,
) -> laravel::Result<Redirect> {
    throttle(&user).await?;
    approve_pairing(&user, &code).await.map_err(refused)?;

    Ok(Redirect::back())
}

fn refused(error: PairingError) -> laravel::Error {
    match error {
        PairingError::Database(error) => error,
        refusal => InvalidInput::new().with("code", refusal.to_string()).into(),
    }
}
