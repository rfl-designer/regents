use laravel::model::{BelongsTo, Faker, IntoCreate, create, factory, model};
use laravel::time::Timestamp;
use serde::{Deserialize, Serialize};

use crate::models::{InvitationRole, User, Workspace};

#[model]
pub struct Member {
    pub id: i64,
    pub workspace_id: i64,
    pub user_id: i64,
    pub role: MemberRole,
    pub removed_at: Option<Timestamp>,
    pub last_channel_id: Option<i64>,
    pub created_at: Timestamp,
    pub updated_at: Timestamp,

    #[belongs_to]
    pub workspace: BelongsTo<Workspace>,
    #[belongs_to]
    pub user: BelongsTo<User>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum MemberRole {
    Owner,
    Admin,
    Member,
}

impl Member {
    pub fn can_change_roles(&self) -> bool {
        self.role == MemberRole::Owner
    }

    pub fn can_change_timezone(&self) -> bool {
        self.role == MemberRole::Owner
    }

    pub fn can_manage_invitations(&self) -> bool {
        matches!(self.role, MemberRole::Owner | MemberRole::Admin)
    }

    /// Moderation: an `Owner` or `Admin` deletes the `Message` of any author.
    pub fn can_moderate_messages(&self) -> bool {
        matches!(self.role, MemberRole::Owner | MemberRole::Admin)
    }

    pub fn can_manage_agents(&self) -> bool {
        matches!(self.role, MemberRole::Owner | MemberRole::Admin)
    }

    /// The "Auditoria" of the `Workspace`: every `AuditEvent` of it, for the `Owner` and the `Admin`.
    pub fn can_read_audit(&self) -> bool {
        matches!(self.role, MemberRole::Owner | MemberRole::Admin)
    }

    pub fn can_invite_as(&self, role: InvitationRole) -> bool {
        match self.role {
            MemberRole::Owner => true,
            MemberRole::Admin => role == InvitationRole::Member,
            MemberRole::Member => false,
        }
    }

    pub fn can_remove(&self, target: &Member) -> bool {
        self.id == target.id
            || match self.role {
                MemberRole::Owner => true,
                MemberRole::Admin => target.role == MemberRole::Member,
                MemberRole::Member => false,
            }
    }
}

#[factory(Member)]
pub struct MemberFactory;

impl MemberFactory {
    fn definition(_fake: &mut Faker) -> impl IntoCreate<Member> {
        create!(Member {
            workspace: Workspace::factory(),
            user: User::factory(),
            role: MemberRole::Member,
        })
    }

    pub fn owner(self) -> Self {
        self.state(|member, _| member.role(MemberRole::Owner))
    }

    pub fn admin(self) -> Self {
        self.state(|member, _| member.role(MemberRole::Admin))
    }

    pub fn removed(self) -> Self {
        self.state(|member, _| member.removed_at(laravel::now()))
    }
}
