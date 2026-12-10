use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, model};
use laravel::time::Timestamp;

use crate::models::User;

/// One browser of a `User` that takes Web Push, for every `Workspace`.
#[model]
pub struct PushSubscription {
    pub id: i64,
    pub user_id: i64,
    pub endpoint: String,
    pub p256dh: String,
    pub auth: String,
    pub browser: String,
    pub last_success_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub user: BelongsTo<User>,
}

/// The PKCS#8 key the server signs its Web Push with: the table holds one row.
#[model]
pub struct VapidSecret {
    pub id: i64,
    #[default]
    pub singleton: bool,
    #[serde(skip)]
    pub pkcs8: Encrypted<String>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}
