use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;

use crate::models::User;
use crate::support::totp;

/// The second factor of a `User`: `pending` until they confirm a code, then `active`.
#[model]
pub struct UserTotp {
    pub id: i64,
    pub user_id: i64,
    /// The Base32 text the authenticator app holds.
    #[serde(skip)]
    pub secret: Encrypted<String>,
    pub confirmed_at: Option<Timestamp>,
    /// The step of the last code accepted: a code of this step or an earlier one does not hold again.
    pub last_used_step: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl UserTotp {
    pub fn is_active(&self) -> bool {
        self.confirmed_at.is_some()
    }

    pub fn secret_bytes(&self) -> Vec<u8> {
        totp::from_base32(&self.secret).unwrap_or_default()
    }
}

#[factory(UserTotp)]
pub struct UserTotpFactory;

impl UserTotpFactory {
    /// The Base32 of `12345678901234567890`, the secret of the RFC 6238 vectors.
    pub const SECRET: &str = "GEZDGNBVGY3TQOJQGEZDGNBVGY3TQOJQ";

    fn definition(_fake: &mut Faker) -> impl IntoCreate<UserTotp> {
        create!(UserTotp {
            user: User::factory(),
            secret: Self::SECRET,
        })
    }

    pub fn active(self) -> Self {
        self.state(|totp, _| totp.confirmed_at(laravel::now()))
    }
}
