use laravel::model::model;
use laravel::time::{Timestamp, ToSpan};

use crate::models::DevicePlatform;

#[model]
pub struct PairingRequest {
    pub id: i64,
    pub device_code_hash: String,
    pub user_code: String,
    pub hostname: String,
    pub platform: DevicePlatform,
    pub daemon_version: String,
    pub approved_at: Option<Timestamp>,
    pub approved_by_user_id: Option<i64>,
    pub device_id: Option<i64>,
    pub consumed_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PairingState {
    Pending,
    Approved,
    Consumed,
    Expired,
}

impl PairingRequest {
    pub const LIFETIME_MINUTES: i64 = 10;

    /// Neither the request nor its approval may be older than the lifetime, so a forgotten approval can't be
    /// claimed later.
    pub fn state(&self, now: impl Into<Timestamp>) -> PairingState {
        let now = now.into();
        let alive = |since: Timestamp| since + Self::LIFETIME_MINUTES.minutes() >= now;

        match (self.consumed_at, self.approved_at) {
            (Some(_), _) => PairingState::Consumed,
            (None, Some(approved_at)) if alive(approved_at) => PairingState::Approved,
            (None, None) if alive(self.created_at) => PairingState::Pending,
            _ => PairingState::Expired,
        }
    }
}
