use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::do_not_disturb::save_settings;
use crate::models::{User, is_known_timezone};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateSettings {
    #[validate(required.message("Escolha o fuso."), max_length(64).message("Fuso desconhecido."))]
    pub timezone: String,
    pub hide_preview: bool,
}

/// The choices of the `User` hold for every `Workspace`, so the route has no `{workspace}`.
pub async fn update(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<UpdateSettings>,
) -> laravel::Result<Redirect> {
    let timezone = form.timezone.trim();
    if !is_known_timezone(timezone) {
        return Err(InvalidInput::new()
            .with(
                "timezone",
                "Fuso desconhecido. Use um nome IANA, como America/Sao_Paulo.",
            )
            .into());
    }
    save_settings(&user, timezone, form.hide_preview).await?;

    Ok(Redirect::back())
}
