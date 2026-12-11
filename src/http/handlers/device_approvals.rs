use laravel::inertia::{self, Inertia, Page, ValidationErrors, props};
use laravel::prelude::*;
use laravel::rate_limit::{self, Limit};
use serde_json::json;

use crate::actions::devices::{PairingError, approve_pairing, pending_pairing};
use crate::http::handlers::home::home_workspace_id;
use crate::models::User;
use crate::support::tokens::format_user_code;

#[laravel::query]
pub struct Prefill {
    pub code: Option<String>,
}

pub async fn create(Authenticated(_user): Authenticated<User>, Query(prefill): Query<Prefill>) -> Page {
    inertia::render("devices/Pair", props! { code => prefill.code.unwrap_or_default() })
}

pub async fn show(
    Authenticated(user): Authenticated<User>,
    inertia: Inertia,
    Params(code): Params<String>,
) -> laravel::Result<Page> {
    throttle(&user).await?;

    match pending_pairing(&code).await {
        Ok(request) => {
            let user_code = format_user_code(&request.user_code);

            Ok(inertia.render(
                "devices/Pair",
                props! {
                    code => user_code.clone(),
                    request => json!({
                        "hostname": request.hostname,
                        "platform": request.platform,
                        "user_code": user_code,
                    }),
                },
            ))
        }
        Err(PairingError::Database(error)) => Err(error),
        Err(refusal) => Ok(refused(&inertia, &code, &refusal)),
    }
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    inertia: Inertia,
    Params(code): Params<String>,
) -> laravel::Result<Response> {
    throttle(&user).await?;

    match approve_pairing(&user, &code).await {
        Ok(_) => {
            let destination = match home_workspace_id(&user).await? {
                Some(workspace_id) => format!("/workspaces/{workspace_id}/devices"),
                None => "/workspaces/create?device_approved=1".to_owned(),
            };

            Ok(Redirect::to(destination).into_response())
        }
        Err(PairingError::Database(error)) => Err(error),
        Err(refusal) => Ok(refused(&inertia, &code, &refusal).into_response()),
    }
}

pub async fn throttle(user: &User) -> laravel::Result<()> {
    rate_limit::attempt(&format!("device-approval:{}", user.id), Limit::per_minute(10)).await??;

    Ok(())
}

fn refused(inertia: &Inertia, code: &str, refusal: &PairingError) -> Page {
    inertia.with_errors(ValidationErrors::new().with("code", refusal.to_string()));

    inertia.render("devices/Pair", props! { code => code })
}
