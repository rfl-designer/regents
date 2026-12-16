use laravel::db;
use laravel::hash::{Password, PasswordHash};
use laravel::model::{create, update};

use crate::actions::totp::{ConfirmedTotp, create_active};
use crate::actions::workspaces::create_workspace;
use crate::models::{SetupToken, User};
use crate::support::tokens::token_hash;

#[laravel::input]
#[validate(anyone)]
pub struct SetupInput {
    #[validate(
        required.message("Informe o seu nome."),
        max_length(80).message("O nome tem no máximo 80 caracteres."),
    )]
    pub name: String,
    #[validate(
        required.message("Informe o e-mail."),
        email.message("Informe um e-mail válido."),
    )]
    pub email: String,
    #[validate(
        required.message("Informe a senha."),
        min_length(12).message("A senha tem no mínimo 12 caracteres."),
        max_length(128).message("A senha tem no máximo 128 caracteres."),
    )]
    pub password: Password,
    #[validate(
        required.message("Informe o nome do Workspace."),
        max_length(80).message("O nome tem no máximo 80 caracteres."),
    )]
    pub workspace_name: String,
}

/// The first `User` and Workspace, with the password already hashed: a sign-up through Funnel keeps only the hash.
pub struct NewSetup {
    pub name: String,
    pub email: String,
    pub password: PasswordHash,
    pub workspace_name: String,
}

#[derive(Debug, thiserror::Error)]
pub enum SetupError {
    #[error("unknown setup token")]
    Unknown,
    #[error("the setup token is used, expired or superseded")]
    Invalid,
    #[error("the email already has an account")]
    EmailTaken,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for SetupError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// With `Some(totp)`, the `User` is born with that TOTP `active`. The token, the e-mail and the TOTP are checked again
/// here, under the lock of the token: nothing is written when one of them no longer holds.
pub async fn redeem_setup_token(token: &str, new: NewSetup, totp: Option<ConfirmedTotp>) -> Result<User, SetupError> {
    let email = new.email.trim().to_lowercase();

    db::transaction(async |tx| {
        let Some(mut setup) = SetupToken::query()
            .filter(SetupToken::token_hash.eq(token_hash(token)))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Err(SetupError::Unknown));
        };
        if !setup.is_valid(laravel::now()) {
            return Ok(Err(SetupError::Invalid));
        }
        if User::query().filter(User::email.eq(&email)).exists().await? {
            return Ok(Err(SetupError::EmailTaken));
        }

        update!(setup {
            used_at: laravel::now()
        })
        .await?;
        let user = create!(User {
            name: new.name,
            email,
            password: new.password,
        })
        .await?;
        if let Some(totp) = &totp {
            create_active(&user, totp).await?;
        }
        create_workspace(tx, &user, &new.workspace_name).await?;

        Ok(Ok(user))
    })
    .await
    // Two sign-ups with the same new email can both pass the check above; the unique index refuses the second.
    .unwrap_or_else(|error| {
        Err(if db::is_unique_violation(&error) {
            SetupError::EmailTaken
        } else {
            error.into()
        })
    })
}
