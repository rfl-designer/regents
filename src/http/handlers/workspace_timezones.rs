use laravel::inertia;
use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::workspaces::change_timezone;
use crate::http::current_member::CurrentMember;
use crate::models::is_known_timezone;

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateTimezone {
    #[validate(required.message("Escolha o fuso."), max_length(64).message("Fuso desconhecido."))]
    pub timezone: String,
}

/// Only the `Owner` moves the `Workspace` to another IANA timezone.
pub async fn update(current: CurrentMember, Valid(form): Valid<UpdateTimezone>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_change_timezone(), 403)?;
    let timezone = form.timezone.trim();
    if !is_known_timezone(timezone) {
        return Err(InvalidInput::new()
            .with(
                "timezone",
                "Fuso desconhecido. Use um nome IANA, como America/Sao_Paulo.",
            )
            .into());
    }
    change_timezone(&current.workspace, timezone).await?;
    inertia::flash("notice", format!("Fuso do Workspace: {timezone}."))?;

    Ok(Redirect::back())
}
