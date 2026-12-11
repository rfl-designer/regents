use laravel::crypt::Encrypted;
use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::models::{Member, MemberRole, Workspace};
use crate::support::tokens::token_hash;

#[model]
pub struct Invitation {
    pub id: i64,
    pub workspace_id: i64,
    pub role: InvitationRole,
    pub created_by_member_id: i64,
    pub token_hash: String,
    /// For the link in the list, and gone when the invitation is accepted or revoked.
    #[serde(skip)]
    pub token: Option<Encrypted<String>>,
    pub expires_at: Timestamp,
    pub accepted_at: Option<Timestamp>,
    pub accepted_by_user_id: Option<i64>,
    pub revoked_at: Option<Timestamp>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to(foreign_key = "created_by_member_id")]
    pub created_by: BelongsTo<Member>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum InvitationRole {
    Admin,
    Member,
}

impl From<InvitationRole> for MemberRole {
    fn from(role: InvitationRole) -> Self {
        match role {
            InvitationRole::Admin => MemberRole::Admin,
            InvitationRole::Member => MemberRole::Member,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum InvitationStatus {
    Pending,
    Accepted,
    Expired,
    Revoked,
}

impl Invitation {
    pub const LIFETIME_DAYS: i64 = 7;

    pub fn status(&self, now: impl Into<Timestamp>) -> InvitationStatus {
        if self.accepted_at.is_some() {
            InvitationStatus::Accepted
        } else if self.revoked_at.is_some() {
            InvitationStatus::Revoked
        } else if self.expires_at <= now.into() {
            InvitationStatus::Expired
        } else {
            InvitationStatus::Pending
        }
    }
}

#[factory(Invitation)]
pub struct InvitationFactory;

impl InvitationFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Invitation> {
        create!(Invitation {
            workspace: Workspace::factory(),
            role: InvitationRole::Member,
            created_by: Member::factory(),
            token_hash: token_hash(&laravel::str::random(43)),
            expires_at: laravel::now() + Invitation::LIFETIME_DAYS.days(),
        })
    }

    pub fn token(self, token: &str) -> Self {
        let hash = token_hash(token);
        self.state(move |invitation, _| invitation.token_hash(hash.clone()))
    }

    pub fn accepted(self) -> Self {
        self.state(|invitation, _| invitation.accepted_at(laravel::now()))
    }

    pub fn revoked(self) -> Self {
        self.state(|invitation, _| invitation.revoked_at(laravel::now()))
    }

    pub fn expired(self) -> Self {
        self.state(|invitation, _| invitation.expires_at(laravel::now() - 1.minutes()))
    }
}
