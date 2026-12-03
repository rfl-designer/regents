use laravel::model::{Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};

use crate::support::tokens::token_hash;

#[model]
pub struct SetupToken {
    pub id: i64,
    pub token_hash: String,
    pub expires_at: Timestamp,
    pub used_at: Option<Timestamp>,
    pub superseded_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

impl SetupToken {
    pub const LIFETIME_HOURS: i64 = 24;

    pub fn is_valid(&self, now: impl Into<Timestamp>) -> bool {
        self.used_at.is_none() && self.superseded_at.is_none() && self.expires_at > now.into()
    }
}

#[factory(SetupToken)]
pub struct SetupTokenFactory;

impl SetupTokenFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<SetupToken> {
        create!(SetupToken {
            token_hash: token_hash(&laravel::str::random(43)),
            expires_at: laravel::now() + SetupToken::LIFETIME_HOURS.hours(),
        })
    }

    pub fn token(self, token: &str) -> Self {
        let hash = token_hash(token);
        self.state(move |setup, _| setup.token_hash(hash.clone()))
    }

    pub fn used(self) -> Self {
        self.state(|setup, _| setup.used_at(laravel::now()))
    }

    pub fn superseded(self) -> Self {
        self.state(|setup, _| setup.superseded_at(laravel::now()))
    }
}
