use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

use crate::models::User;
use crate::support::tokens::token_hash;

/// A Link de recadastro: the single-use URL where a `User` sets up a new TOTP after the host removed the old one.
#[model]
pub struct TotpResetToken {
    pub id: i64,
    pub user_id: i64,
    pub token_hash: String,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub superseded_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

impl TotpResetToken {
    pub const LIFETIME_HOURS: i64 = 24;

    pub fn is_valid(&self, now: impl Into<Timestamp>) -> bool {
        self.used_at.is_none() && self.superseded_at.is_none() && self.expires_at > now.into()
    }
}

#[factory(TotpResetToken)]
pub struct TotpResetTokenFactory;

impl TotpResetTokenFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<TotpResetToken> {
        create!(TotpResetToken {
            user: User::factory(),
            token_hash: token_hash(&laravel::str::random(43)),
            expires_at: laravel::now() + TotpResetToken::LIFETIME_HOURS.hours(),
        })
    }
}
