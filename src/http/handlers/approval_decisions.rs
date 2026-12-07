use laravel::prelude::*;
use serde_json::json;

use crate::actions::approvals::{DecideError, Decision, decide};
use crate::http::current_member::CurrentMember;
use crate::models::{ApprovalContext, ApprovalPayload, ApprovalRequest, Run};

const MAX_REASON: usize = 1000;

#[laravel::input]
pub struct DecideApproval {
    pub decision: String,
    pub reason: Option<String>,
}

pub async fn store(
    current: CurrentMember,
    Params((_, approval_id)): Params<(i64, i64)>,
    Json(form): Json<DecideApproval>,
) -> laravel::Result<Response> {
    let approval = ApprovalRequest::find(approval_id).await?.or_abort(404)?;
    let run = Run::find_or_fail(approval.run_id).await?;
    let context = ApprovalContext::of_run(&run).await?;
    laravel::abort_unless(context.agent.workspace_id == current.workspace.id, 404)?;

    let owner = context.owner_user_id == current.user.id;
    let participates = current.participates(run.channel_id).await?;
    laravel::abort_unless(owner || participates, 404)?;
    laravel::abort_unless(owner || (participates && !context.grant.approvals_locked), 403)?;

    let decision = match parse(&form) {
        Ok(decision) => decision,
        Err(error) => return Ok(refused(error)),
    };
    let viewer = |approval: &ApprovalRequest| {
        ApprovalPayload::for_viewer(approval, &context, current.user.id, current.member.id, participates)
    };

    Ok(
        match decide(approval.id, &current.member, &current.user.name, decision).await {
            Ok(approval) => Json(json!({ "approval": viewer(&approval) })).into_response(),
            Err(DecideError::Closed(approval)) => {
                (StatusCode::CONFLICT, Json(json!({ "approval": viewer(&approval) }))).into_response()
            }
            Err(error @ DecideError::NoSessionScope) => refused(&error.to_string()),
            Err(DecideError::Database(error)) => return Err(error),
        },
    )
}

fn parse(form: &DecideApproval) -> Result<Decision, &'static str> {
    let reason = form
        .reason
        .as_deref()
        .map(str::trim)
        .filter(|reason| !reason.is_empty());
    match (form.decision.as_str(), reason) {
        ("approve_once", None) => Ok(Decision::ApproveOnce),
        ("approve_run", None) => Ok(Decision::ApproveRun),
        ("approve_once" | "approve_run", Some(_)) => Err("Só a rejeição leva um motivo."),
        ("reject", Some(reason)) if reason.chars().count() > MAX_REASON => {
            Err("O motivo tem no máximo 1000 caracteres.")
        }
        ("reject", reason) => Ok(Decision::Reject(reason.map(str::to_owned))),
        _ => Err("Decisão desconhecida."),
    }
}

fn refused(error: &str) -> Response {
    (StatusCode::UNPROCESSABLE_ENTITY, Json(json!({ "error": error }))).into_response()
}
