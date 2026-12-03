use laravel::auth::Auth;
use laravel::hash::Password;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::InvalidInput;

use crate::actions::invitations::{Acceptor, InvitationError, accept_invitation};
use crate::http::handlers::channels;
use crate::models::{Invitation, InvitationStatus, User, Workspace};
use crate::support::tokens::token_hash;

#[laravel::input]
#[validate(anyone)]
pub struct SignUp {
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
        min_length(8).message("A senha tem no mínimo 8 caracteres."),
        max_length(128).message("A senha tem no máximo 128 caracteres."),
    )]
    pub password: Password,
}

pub async fn show(auth: Auth<User>, session: Session, Params(token): Params<String>) -> laravel::Result<Page> {
    let invitation = Invitation::query()
        .filter(Invitation::token_hash.eq(token_hash(&token)))
        .first()
        .await?
        .or_abort(404)?;
    let status = invitation.status(laravel::now());
    if status != InvitationStatus::Pending {
        return Ok(unavailable(status));
    }
    let signed_in = auth.check().await?;
    if !signed_in {
        // "Já tenho conta — entrar" comes back here after the login.
        session.put("url.intended", format!("/invitations/{token}"));
    }
    let workspace = Workspace::find_or_fail(invitation.workspace_id).await?;

    Ok(inertia::render(
        "invitations/Accept",
        props! {
            workspace => workspace.name,
            role => invitation.role,
            signed_in => signed_in,
        },
    ))
}

pub async fn store(auth: Auth<User>, Params(token): Params<String>, request: Request) -> laravel::Result<Response> {
    let acceptor = match auth.user().await? {
        Some(user) => Acceptor::Existing(user),
        None => {
            let SignUp { name, email, password } = request.validate().await?;
            Acceptor::New { name, email, password }
        }
    };
    let signs_up = matches!(acceptor, Acceptor::New { .. });

    let (user, member) = match accept_invitation(&token, acceptor).await {
        Ok(accepted) => accepted,
        Err(InvitationError::Unknown) => return Err(laravel::abort(404)),
        Err(InvitationError::NotPending(status)) => return Ok(unavailable(status).into_response()),
        Err(InvitationError::AlreadyMember) => {
            return Err(InvalidInput::new()
                .with("form", InvitationError::AlreadyMember.to_string())
                .into());
        }
        Err(InvitationError::EmailTaken) => {
            return Err(InvalidInput::new()
                .with("email", InvitationError::EmailTaken.to_string())
                .into());
        }
        Err(InvitationError::Database(error)) => return Err(error),
    };
    if signs_up {
        auth.login(&user).remember(true).await?;
    }
    let workspace = Workspace::find_or_fail(member.workspace_id).await?;
    let general = workspace.default_channel_id.or_abort(500)?;

    Ok(channels::redirect(workspace.id, general).into_response())
}

fn unavailable(status: InvitationStatus) -> Page {
    let message = match status {
        InvitationStatus::Accepted => "Este convite já foi usado.",
        InvitationStatus::Expired => "Este convite expirou.",
        _ => "Este convite foi revogado.",
    };

    inertia::render("invitations/Unavailable", props! { message => message })
}
