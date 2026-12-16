use laravel::auth::Auth;
use laravel::prelude::*;
use laravel::validation::ValidRequest;

use crate::actions::invitations::Acceptor;
use crate::http::handlers::two_factor_challenges::Challenge;
use crate::http::handlers::{invitation_acceptances, setup_totps};
use crate::models::User;

/// The code of the TOTP step of an acceptance through Funnel: only the right one creates the `User`, its TOTP and the
/// `Member`.
pub async fn store(
    auth: Auth<User>,
    session: Session,
    Params(token): Params<String>,
    form: ValidRequest<Challenge>,
) -> laravel::Result<Response> {
    let back = format!("/invitations/{token}");
    let (pending, totp) = match setup_totps::confirmed(&session, &token, &form.code, &back).await? {
        Ok(confirmed) => confirmed,
        Err(answer) => return Ok(answer),
    };
    let acceptor = Acceptor::New {
        password: pending.password(),
        name: pending.name,
        email: pending.email,
        totp: Some(totp),
    };

    invitation_acceptances::complete(&auth, &session, &token, acceptor, None).await
}
