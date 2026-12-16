use laravel::db;
use laravel::hash::PasswordHash;
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::actions::audit_events::{self, Subject};
use crate::actions::channels::join_channel;
use crate::actions::totp::{ConfirmedTotp, create_active};
use crate::events::MembershipChanged;
use crate::models::{
    AuditAction, AuditSubject, Channel, Invitation, InvitationRole, InvitationStatus, Member, MemberRole, User,
    Workspace,
};
use crate::support::tokens::token_hash;

pub enum Acceptor {
    Existing(Box<User>),
    /// The password comes hashed; with `Some(totp)` the `User` is born with that TOTP `active`.
    New {
        name: String,
        email: String,
        password: PasswordHash,
        totp: Option<ConfirmedTotp>,
    },
}

#[derive(Debug, thiserror::Error)]
pub enum InvitationError {
    #[error("unknown invitation token")]
    Unknown,
    #[error("the invitation is {0:?}")]
    NotPending(InvitationStatus),
    #[error("Você já faz parte deste Workspace.")]
    AlreadyMember,
    #[error("Este e-mail já tem conta. Entre para aceitar o convite.")]
    EmailTaken,
    #[error("{0}")]
    Database(laravel::Error),
}

// `laravel::Error` isn't a `std::error::Error`, so thiserror's `#[from]` can't derive this.
impl From<laravel::Error> for InvitationError {
    fn from(error: laravel::Error) -> Self {
        Self::Database(error)
    }
}

/// Creates a `Pending` invitation of `role` that `member` sends, and records it for `actor`.
pub async fn create_invitation(
    actor: &User,
    member: &Member,
    role: InvitationRole,
    token: &str,
    expires_at: Timestamp,
) -> laravel::Result<Invitation> {
    db::transaction(async |_| {
        let invitation = create!(Invitation {
            workspace_id: member.workspace_id,
            role: role,
            created_by_member_id: member.id,
            token_hash: token_hash(token),
            token: token,
            expires_at: expires_at,
        })
        .await?;
        audit_events::created(
            actor,
            Subject::new(
                Some(invitation.workspace_id),
                AuditSubject::Invitation,
                invitation.id,
                &format!("{role:?}"),
            ),
            invitation_fields(&invitation),
        )
        .await?;

        Ok(invitation)
    })
    .await
}

/// Revoking twice records one `AuditEvent`, with the fields the first one found.
pub async fn revoke_invitation(actor: &User, invitation: Invitation) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut invitation = Invitation::query()
            .filter(Invitation::id.eq(invitation.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        // The page read the status without this lock: an acceptance may have committed since.
        if invitation.status(laravel::now()) != InvitationStatus::Pending {
            return Ok(());
        }
        let before = invitation_fields(&invitation);
        update!(invitation {
            revoked_at: laravel::now(),
            token: None::<&str>,
        })
        .await?;
        audit_events::changed(
            actor,
            Subject::new(
                Some(invitation.workspace_id),
                AuditSubject::Invitation,
                invitation.id,
                &format!("{:?}", invitation.role),
            ),
            AuditAction::Revoked,
            before,
            invitation_fields(&invitation),
        )
        .await
    })
    .await
}

/// The fields of an `Invitation` that an `AuditEvent` records: its role, and whether it was revoked.
fn invitation_fields(invitation: &Invitation) -> Value {
    json!({ "role": invitation.role, "revoked": invitation.revoked_at.is_some() })
}

pub async fn accept_invitation(token: &str, acceptor: Acceptor) -> Result<(User, Member), InvitationError> {
    let creates_user = matches!(acceptor, Acceptor::New { .. });

    db::transaction(async |tx| {
        let Some(mut invitation) = Invitation::query()
            .filter(Invitation::token_hash.eq(token_hash(token)))
            .lock_for_update()
            .first()
            .await?
        else {
            return Ok(Err(InvitationError::Unknown));
        };
        let status = invitation.status(laravel::now());
        if status != InvitationStatus::Pending {
            return Ok(Err(InvitationError::NotPending(status)));
        }

        let user = match acceptor {
            Acceptor::Existing(user) => *user,
            Acceptor::New {
                name,
                email,
                password,
                totp,
            } => {
                let email = email.trim().to_lowercase();
                if User::query().filter(User::email.eq(&email)).exists().await? {
                    return Ok(Err(InvitationError::EmailTaken));
                }
                let user = create!(User { name, email, password }).await?;
                if let Some(totp) = &totp {
                    create_active(&user, totp).await?;
                }
                user
            }
        };

        let role = MemberRole::from(invitation.role);
        let existing = Member::query()
            .filter(Member::workspace_id.eq(invitation.workspace_id) & Member::user_id.eq(user.id))
            .first()
            .await?;
        let member = match existing {
            Some(member) if member.removed_at.is_none() => return Ok(Err(InvitationError::AlreadyMember)),
            Some(mut member) => {
                update!(member {
                    removed_at: None::<Timestamp>,
                    role: role,
                })
                .await?;
                member
            }
            None => {
                create!(Member {
                    workspace_id: invitation.workspace_id,
                    user_id: user.id,
                    role,
                })
                .await?
            }
        };

        let workspace = Workspace::find_or_fail(invitation.workspace_id).await?;
        let general = Channel::find_or_fail(workspace.default_channel_id.or_abort(500)?).await?;
        join_channel(tx, &member, &general).await?;
        update!(invitation {
            accepted_at: laravel::now(),
            accepted_by_user_id: user.id,
            token: None::<&str>,
        })
        .await?;
        let changed = MembershipChanged {
            workspace_id: workspace.id,
            user_id: user.id,
        };
        tx.after_commit(|| async move { changed.dispatch().await }).await?;

        Ok(Ok((user, member)))
    })
    .await
    // Two sign-ups with the same new email can both pass the check above; the unique index refuses the second.
    .unwrap_or_else(|error| {
        Err(if creates_user && db::is_unique_violation(&error) {
            InvitationError::EmailTaken
        } else {
            error.into()
        })
    })
}
