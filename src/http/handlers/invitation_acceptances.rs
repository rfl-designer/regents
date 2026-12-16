use laravel::auth::Auth;
use laravel::hash::{self, Password};
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::session::Session;
use laravel::validation::InvalidInput;

use crate::actions::accounts::link_tailscale;
use crate::actions::invitations::{Acceptor, InvitationError, accept_invitation};
use crate::actions::totp::{PENDING_SIGNUP, PendingSignup, VERIFIED, pending_signup};
use crate::http::handlers::channels;
use crate::models::{Invitation, InvitationStatus, User, Workspace};
use crate::support::tailscale::{login_of, via_funnel};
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
        min_length(12).message("A senha tem no mínimo 12 caracteres."),
        max_length(128).message("A senha tem no máximo 128 caracteres."),
    )]
    pub password: Password,
}

#[laravel::input]
#[validate(anyone)]
pub struct Linking {
    #[serde(default)]
    pub link_tailscale: bool,
}

pub async fn show(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    request: Request,
) -> laravel::Result<Page> {
    let invitation = Invitation::query()
        .filter(Invitation::token_hash.eq(token_hash(&token)))
        .first()
        .await?
        .or_abort(404)?;
    let status = invitation.status(laravel::now());
    if status != InvitationStatus::Pending {
        return Ok(unavailable(status));
    }
    let user = auth.user().await?;
    let signed_in = user.is_some();
    if !signed_in {
        // "Já tenho conta — entrar" comes back here after the login.
        session.put("url.intended", format!("/invitations/{token}"));
    }
    let workspace = Workspace::find_or_fail(invitation.workspace_id).await?;
    let mut props = props! {
        workspace => workspace.name,
        role => invitation.role,
        signed_in => signed_in,
        tailscale_login => login_of(&request).filter(|_| user.is_none_or(|user| user.tailscale_login.is_none())),
    };
    let pending = pending_signup(&session, &token).filter(|_| !signed_in);
    let secret_on_page = pending.is_some();
    if let Some(pending) = pending {
        props.insert("enrollment", pending.enrollment()?);
    }

    // The secret on the page must not stay readable in the browser's history.
    Ok(inertia::render("invitations/Accept", props).encrypt_history(secret_on_page))
}

/// Through Funnel a new `User` only opens the TOTP step: `invitation_totps::store` creates it after the code.
pub async fn store(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    request: Request,
) -> laravel::Result<Response> {
    let Linking { link_tailscale: links } = request.validate().await?;
    let acceptor = match auth.user().await? {
        Some(user) => Acceptor::Existing(Box::new(user)),
        None => {
            let SignUp { name, email, password } = request.validate().await?;
            if via_funnel(&request) {
                return start_signup(&session, &token, name, &email, &password).await;
            }
            Acceptor::New {
                name,
                email,
                password: hash::make(&password).await?,
                totp: None,
            }
        }
    };

    complete(
        &auth,
        &session,
        &token,
        acceptor,
        links.then(|| login_of(&request)).flatten(),
    )
    .await
}

/// Checks what the code step cannot fix (the invitation and the e-mail) and keeps the details in the session.
async fn start_signup(
    session: &Session,
    token: &str,
    name: String,
    email: &str,
    password: &Password,
) -> laravel::Result<Response> {
    let invitation = Invitation::query()
        .filter(Invitation::token_hash.eq(token_hash(token)))
        .first()
        .await?
        .or_abort(404)?;
    let status = invitation.status(laravel::now());
    if status != InvitationStatus::Pending {
        return Ok(unavailable(status).into_response());
    }
    if User::query()
        .filter(User::email.eq(email.trim().to_lowercase()))
        .exists()
        .await?
    {
        return Err(InvalidInput::new()
            .with("email", InvitationError::EmailTaken.to_string())
            .into());
    }
    session.put(
        PENDING_SIGNUP,
        PendingSignup::start(session, token, name, email, password, None).await?,
    );

    Ok(Redirect::to(format!("/invitations/{token}")).into_response())
}

/// Accepts the invitation, links the Tailscale `login` when given, and logs a new `User` in with "remember me"; the
/// errors answer as the form does.
pub async fn complete(
    auth: &Auth<User>,
    session: &Session,
    token: &str,
    acceptor: Acceptor,
    login: Option<String>,
) -> laravel::Result<Response> {
    let signs_up = matches!(acceptor, Acceptor::New { .. });
    let verified = matches!(acceptor, Acceptor::New { totp: Some(_), .. });

    let (user, member) = match accept_invitation(token, acceptor).await {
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
    if user.tailscale_login.is_none()
        && let Some(login) = login
    {
        // The box only offers a login with no link, so a refusal here is a race: the invitation stays accepted.
        link_tailscale(&user, &login).await?;
    }
    if signs_up {
        auth.login(&user).remember(true).await?;
    }
    if verified {
        session.put(VERIFIED, user.id);
        // The back button must not bring back the page with the secret of the account just created.
        inertia::clear_history()?;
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
