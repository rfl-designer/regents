use laravel::db::Json;
use laravel::model::update;
use laravel::prelude::*;

use crate::http::current_member::CurrentMember;
use crate::http::onboarding::has_completed_run;
use crate::models::{MemberRole, OnboardingStep};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateOnboarding {
    pub deferred: Vec<OnboardingStep>,
}

/// The steps that the `Owner` leaves for later. The first `Run` is the goal of the guide, so it is never one of them.
pub async fn update(mut current: CurrentMember, Valid(form): Valid<UpdateOnboarding>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.role == MemberRole::Owner, 403)?;
    let mut deferred = form.deferred;
    deferred.retain(|step| *step != OnboardingStep::Run);
    let workspace = &mut current.workspace;
    update!(workspace {
        onboarding_deferred: Json(deferred),
    })
    .await?;

    Ok(Redirect::back())
}

/// "Ocultar o guia", once the first `Run` finished.
pub async fn destroy(mut current: CurrentMember) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.role == MemberRole::Owner, 403)?;
    laravel::abort_unless(has_completed_run(current.workspace.id).await?, 409)?;
    let workspace = &mut current.workspace;
    update!(workspace {
        onboarding_hidden_at: laravel::now(),
    })
    .await?;

    Ok(Redirect::back())
}
