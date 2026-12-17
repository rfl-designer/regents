//! The second factor of a `User`. It hides the algorithm, the encrypted secret and the guard against a code used twice.

use laravel::crypt;
use laravel::db;
use laravel::hash::{self, Password, PasswordHash};
use laravel::model::{create, update};
use laravel::session::Session;
use laravel::time::ToSpan;
use qrcode::QrCode;
use qrcode::render::svg;
use serde::{Deserialize, Serialize};

use crate::actions::accounts::end_streams;
use crate::models::{TotpResetToken, User, UserTotp};
use crate::support::tokens::token_hash;
use crate::support::totp;

/// The session key with the id of the `User` whose session passed through the TOTP.
pub const VERIFIED: &str = "totp.verified";

/// The session key of a login through Funnel that passed the password and waits for the code.
pub const PENDING_LOGIN: &str = "totp.pending_login";

/// How long a `PendingLogin` waits for the code.
pub const PENDING_LOGIN_SECONDS: i64 = 300;

/// The session key of a sign-up through Funnel, an Invitation or a setup link, that waits for the first code.
pub const PENDING_SIGNUP: &str = "totp.pending_signup";

/// How long a `PendingSignup` waits for the code.
pub const PENDING_SIGNUP_SECONDS: i64 = 900;

/// The session key of a Link de recadastro that passed the password and waits for the first code of the new TOTP.
pub const RESET: &str = "totp.reset";

/// How long a `PendingReset` waits for the code.
pub const RESET_SECONDS: i64 = 900;

/// The password step of a login through Funnel: who passed it, whether they asked to be remembered, and when.
#[derive(Serialize, Deserialize)]
pub struct PendingLogin {
    pub user_id: i64,
    pub remember: bool,
    pub started_at: i64,
}

impl PendingLogin {
    pub fn expired(&self, now: i64) -> bool {
        now - self.started_at > PENDING_LOGIN_SECONDS
    }
}

/// The details of a sign-up through Funnel, kept in the session until the first code: nothing goes to the database
/// before it. The session holds the hash of the password and the secret encrypted with the `APP_KEY`, never the text.
#[derive(Serialize, Deserialize)]
pub struct PendingSignup {
    /// The hash of the URL token, so the code of one link never completes another.
    pub token_hash: String,
    pub name: String,
    pub email: String,
    pub password_hash: String,
    /// Only for a setup link: the name of the first Workspace.
    pub workspace_name: Option<String>,
    secret: String,
    pub started_at: i64,
}

impl PendingSignup {
    /// The same details sent again for the same link, such as from a second tab, keep the secret of the live
    /// sign-up: the first tab still shows it. Other details get a new secret, so the code of the first tab never
    /// creates the account of the second one.
    pub async fn start(
        session: &Session,
        token: &str,
        name: String,
        email: &str,
        password: &Password,
        workspace_name: Option<String>,
    ) -> laravel::Result<Self> {
        let email = email.trim().to_lowercase();
        let secret = match pending_signup(session, token) {
            Some(live)
                if live.name == name
                    && live.email == email
                    && live.workspace_name == workspace_name
                    && hash::check(password, &live.password_hash).await =>
            {
                live.secret
            }
            _ => crypt::encrypt_string(&totp::base32(&totp::new_secret()))?,
        };

        Ok(Self {
            token_hash: token_hash(token),
            name,
            email,
            password_hash: hash::make(password).await?.into_string(),
            workspace_name,
            secret,
            started_at: laravel::now().timestamp().as_second(),
        })
    }

    pub fn is_for(&self, token: &str) -> bool {
        self.token_hash == token_hash(token)
    }

    pub fn expired(&self, now: i64) -> bool {
        now - self.started_at > PENDING_SIGNUP_SECONDS
    }

    pub fn password(&self) -> PasswordHash {
        PasswordHash::from(self.password_hash.as_str())
    }

    pub fn enrollment(&self) -> laravel::Result<Enrollment> {
        Ok(enrollment_of(&self.email, &self.secret_bytes()?))
    }

    /// The TOTP to create with the `User`, when `code` holds for the secret.
    pub fn confirm(&self, code: &str) -> laravel::Result<Option<ConfirmedTotp>> {
        let secret = self.secret_bytes()?;

        Ok(totp::matching_step(&secret, code, now_step()).map(|step| ConfirmedTotp { secret, step }))
    }

    fn secret_bytes(&self) -> laravel::Result<Vec<u8>> {
        totp::from_base32(&crypt::decrypt_string(&self.secret)?)
            .ok_or_else(|| laravel::Error::msg("the secret of a pending sign-up is not Base32"))
    }
}

/// The `PendingSignup` of the link with `token`, while it still waits for the code.
pub fn pending_signup(session: &Session, token: &str) -> Option<PendingSignup> {
    session
        .get::<PendingSignup>(PENDING_SIGNUP)
        .filter(|pending| pending.is_for(token) && !pending.expired(laravel::now().timestamp().as_second()))
}

/// The password step of a Link de recadastro: the new secret waits in the session, encrypted, for its first code.
#[derive(Serialize, Deserialize)]
pub struct PendingReset {
    /// The hash of the URL token, so the code of one link never completes another.
    pub token_hash: String,
    /// The digest of the password hash that was checked: a new password ends the step the old one opened.
    password_digest: String,
    secret: String,
    pub started_at: i64,
}

impl PendingReset {
    pub fn start(token: &str, user: &User) -> laravel::Result<Self> {
        Ok(Self {
            token_hash: token_hash(token),
            password_digest: token_hash(user.password.as_str()),
            secret: crypt::encrypt_string(&totp::base32(&totp::new_secret()))?,
            started_at: laravel::now().timestamp().as_second(),
        })
    }

    pub fn is_for(&self, token: &str) -> bool {
        self.token_hash == token_hash(token)
    }

    pub fn holds_password_of(&self, user: &User) -> bool {
        self.password_digest == token_hash(user.password.as_str())
    }

    pub fn expired(&self, now: i64) -> bool {
        now - self.started_at > RESET_SECONDS
    }

    pub fn enrollment(&self, email: &str) -> laravel::Result<Enrollment> {
        Ok(enrollment_of(email, &self.secret_bytes()?))
    }

    /// The TOTP to create, when `code` holds for the secret.
    pub fn confirm(&self, code: &str) -> laravel::Result<Option<ConfirmedTotp>> {
        let secret = self.secret_bytes()?;

        Ok(totp::matching_step(&secret, code, now_step()).map(|step| ConfirmedTotp { secret, step }))
    }

    fn secret_bytes(&self) -> laravel::Result<Vec<u8>> {
        totp::from_base32(&crypt::decrypt_string(&self.secret)?)
            .ok_or_else(|| laravel::Error::msg("the secret of a pending reset is not Base32"))
    }
}

/// What the screen of enrollment shows: the secret as text and as a QR code of the URI.
#[derive(Serialize)]
pub struct Enrollment {
    pub secret: String,
    pub uri: String,
    pub qr_svg: String,
}

#[derive(Debug, thiserror::Error)]
pub enum TotpError {
    #[error("Código inválido.")]
    BadCode,
    #[error("O app autenticador já está cadastrado.")]
    AlreadyActive,
    #[error("{0}")]
    Database(laravel::Error),
}

impl From<laravel::Error> for TotpError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// A TOTP confirmed before its `User` exists, as in the setup and the acceptance of an Invitation.
pub struct ConfirmedTotp {
    pub secret: Vec<u8>,
    pub step: i64,
}

/// A new `pending` secret in place of the old one. An `active` TOTP stays.
pub async fn generate(user: &User) -> Result<Enrollment, TotpError> {
    let secret = totp::new_secret();
    let saved = db::transaction(async |_| {
        // With no row yet, `locked` locks nothing: the row of the `User` keeps two first enrollments apart.
        User::query()
            .filter(User::id.eq(user.id))
            .lock_for_update()
            .first()
            .await?;
        if let Some(existing) = locked(user).await? {
            if existing.is_active() {
                return Ok(false);
            }
            existing.delete().await?;
        }
        create!(UserTotp {
            user_id: user.id,
            secret: totp::base32(&secret),
        })
        .await?;

        Ok(true)
    })
    .await?;

    if !saved {
        return Err(TotpError::AlreadyActive);
    }

    Ok(enrollment_of(&user.email, &secret))
}

pub async fn confirm(user: &User, code: &str) -> Result<(), TotpError> {
    let confirmed = db::transaction(async |_| {
        let Some(mut pending) = locked(user).await?.filter(|row| !row.is_active()) else {
            return Ok(false);
        };
        let Some(step) = totp::matching_step(&pending.secret_bytes(), code, now_step()) else {
            return Ok(false);
        };
        update!(pending {
            confirmed_at: laravel::now(),
            last_used_step: step,
        })
        .await?;

        Ok(true)
    })
    .await?;

    confirmed.then_some(()).ok_or(TotpError::BadCode)
}

/// Only for an `active` TOTP, and only a step after the last one used: the same code never holds twice.
pub async fn verify(user: &User, code: &str) -> Result<(), TotpError> {
    let verified = db::transaction(async |_| {
        let Some(mut active) = locked(user).await?.filter(UserTotp::is_active) else {
            return Ok(false);
        };
        let accepted = totp::matching_step(&active.secret_bytes(), code, now_step())
            .filter(|step| active.last_used_step.is_none_or(|last| *step > last));
        let Some(step) = accepted else {
            return Ok(false);
        };
        update!(active { last_used_step: step }).await?;

        Ok(true)
    })
    .await?;

    verified.then_some(()).ok_or(TotpError::BadCode)
}

pub async fn remove(user: &User) -> laravel::Result<()> {
    UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id))
        .delete()
        .await
        .map(|_| ())
}

/// Only the `pending` row: an `active` one confirmed meanwhile stays.
pub async fn cancel_pending(user: &User) -> laravel::Result<()> {
    UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id) & UserTotp::confirmed_at.is_null())
        .delete()
        .await
        .map(|_| ())
}

pub fn enrollment_of(email: &str, secret: &[u8]) -> Enrollment {
    let secret = totp::base32(secret);
    let uri = totp::otpauth_uri(email, &secret);
    let qr_svg = QrCode::new(uri.as_bytes())
        .expect("an otpauth URI fits in a QR code")
        .render::<svg::Color>()
        .min_dimensions(200, 200)
        .dark_color(svg::Color("#000000"))
        .light_color(svg::Color("#ffffff"))
        .build();

    Enrollment { secret, uri, qr_svg }
}

pub async fn pending_enrollment(user: &User) -> laravel::Result<Option<Enrollment>> {
    let pending = UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id) & UserTotp::confirmed_at.is_null())
        .first()
        .await?;

    Ok(pending.map(|row| enrollment_of(&user.email, &row.secret_bytes())))
}

/// Called inside the transaction of whoever creates the `User`.
pub async fn create_active(user: &User, confirmed: &ConfirmedTotp) -> laravel::Result<()> {
    remove(user).await?;
    create!(UserTotp {
        user_id: user.id,
        secret: totp::base32(&confirmed.secret),
        confirmed_at: laravel::now(),
        last_used_step: confirmed.step,
    })
    .await?;

    Ok(())
}

/// The state the preferences page shows, from one read: `active` and the enrollment never disagree.
pub async fn state_of(user: &User) -> laravel::Result<(bool, Option<Enrollment>)> {
    let row = UserTotp::query().filter(UserTotp::user_id.eq(user.id)).first().await?;

    Ok(match row {
        Some(row) if row.is_active() => (true, None),
        Some(row) => (false, Some(enrollment_of(&user.email, &row.secret_bytes()))),
        None => (false, None),
    })
}

pub async fn is_active_for(user: &User) -> laravel::Result<bool> {
    UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id) & UserTotp::confirmed_at.is_not_null())
        .exists()
        .await
}

/// Removing the TOTP does not change the password hash, so the fingerprint in the sessions and in the remember cookies
/// still matches: they end here, by hand. `keep` is the session of the browser that asked.
pub async fn end_sessions(user: &User, keep: Option<&str>) -> laravel::Result<()> {
    let (user_id, keep) = (user.id, keep.unwrap_or(""));
    db::query!("DELETE FROM sessions WHERE user_id = {user_id} AND id <> {keep}")
        .delete()
        .await?;
    db::query!("UPDATE users SET remember_token = NULL WHERE id = {user_id}")
        .update()
        .await?;

    end_streams(user).await
}

/// Removes the TOTP of `user`, ends every session and returns the token of a new Link de recadastro. Older links stop
/// working.
pub async fn reset(user: &User) -> laravel::Result<String> {
    let token = laravel::str::random(43);
    db::transaction(async |_| {
        // Two resets at once would each leave a live link: the row of the `User` keeps them apart.
        User::query()
            .filter(User::id.eq(user.id))
            .lock_for_update()
            .first()
            .await?;
        remove(user).await?;
        update!(TotpResetToken::query().filter(
            TotpResetToken::user_id.eq(user.id)
                & TotpResetToken::used_at.is_null()
                & TotpResetToken::superseded_at.is_null()
        ) {
            superseded_at: laravel::now()
        })
        .await?;
        create!(TotpResetToken {
            user_id: user.id,
            token_hash: token_hash(&token),
            expires_at: laravel::now() + TotpResetToken::LIFETIME_HOURS.hours(),
        })
        .await
    })
    .await?;
    end_sessions(user, None).await?;

    Ok(token)
}

/// Whether the link still lets `user` set up a TOTP.
pub async fn can_redeem(link: &TotpResetToken, user: &User) -> laravel::Result<bool> {
    Ok(link.is_valid(laravel::now()) && user.disabled_at.is_none() && !is_active_for(user).await?)
}

/// Spends the link and creates the TOTP of `checked`, the `User` as they were when their password was checked.
/// `false` when the link stopped working or the password changed meanwhile.
pub async fn redeem_reset(link: &TotpResetToken, checked: &User, confirmed: &ConfirmedTotp) -> laravel::Result<bool> {
    let (link_id, user_id) = (link.id, checked.id);
    db::transaction(async |_| {
        let user = User::query()
            .filter(User::id.eq(user_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        let mut link = TotpResetToken::query()
            .filter(TotpResetToken::id.eq(link_id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        // An enrollment on the preferences page may be confirming right now: its row is read locked.
        if user.password != checked.password
            || locked(&user).await?.is_some_and(|row| row.is_active())
            || !can_redeem(&link, &user).await?
        {
            return Ok(false);
        }
        create_active(&user, confirmed).await?;
        update!(link {
            used_at: laravel::now()
        })
        .await?;

        Ok(true)
    })
    .await
}

async fn locked(user: &User) -> laravel::Result<Option<UserTotp>> {
    UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id))
        .lock_for_update()
        .first()
        .await
}

fn now_step() -> i64 {
    totp::step_of(laravel::now().timestamp().as_second())
}
