use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::validation::InvalidInput;
use serde_json::{Value, json};

use crate::actions::invitations;
use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{Invitation, InvitationRole, InvitationStatus, Member};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreInvitation {
    pub role: InvitationRole,
}

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    laravel::abort_unless(current.member.can_manage_invitations(), 403)?;
    let invitations: Vec<_> = of_workspace(current.workspace.id)
        .await?
        .iter()
        .map(|invitation| summary(&current.member, invitation))
        .collect();

    Ok(inertia::render(
        "invitations/Index",
        props! {
            shell => shell_props(&current).await?,
            invitations => invitations,
            can_invite_admins => current.member.can_invite_as(InvitationRole::Admin),
        },
    ))
}

/// The newest first, ready for `summary`.
pub async fn of_workspace(workspace_id: i64) -> laravel::Result<Vec<Invitation>> {
    Invitation::query()
        .with(Invitation::created_by.with(Member::user))
        .filter(Invitation::workspace_id.eq(workspace_id))
        .order_by(Invitation::id.desc())
        .get()
        .await
}

/// An invitation as the lists show it. A link is worth its role: an `Admin` does not read the one that makes another
/// `Admin`.
pub fn summary(reader: &Member, invitation: &Invitation) -> Value {
    let status = invitation.status(laravel::now());
    let link = invitation
        .token
        .as_ref()
        .filter(|_| status == InvitationStatus::Pending && reader.can_invite_as(invitation.role))
        .map(|token| laravel::url::to(&format!("/invitations/{}", token.as_str())));

    json!({
        "id": invitation.id,
        "role": invitation.role,
        "created_by": invitation.created_by.user.name,
        "status": status,
        "link": link,
        "expires_at": invitation.expires_at,
    })
}

pub async fn store(current: CurrentMember, Valid(form): Valid<StoreInvitation>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_invite_as(form.role), 403)?;
    let token = laravel::str::random(43);
    let expires_at = (laravel::now() + Invitation::LIFETIME_DAYS.days()).timestamp();
    invitations::create_invitation(&current.user, &current.member, form.role, &token, expires_at).await?;

    Ok(Redirect::back())
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_invitations(), 403)?;
    let invitation = Invitation::query()
        .filter(Invitation::id.eq(id) & Invitation::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)?;
    if invitation.status(laravel::now()) != InvitationStatus::Pending {
        return Err(InvalidInput::new()
            .with("form", "Este convite não está mais pendente.")
            .into());
    }
    invitations::revoke_invitation(&current.user, invitation).await?;

    Ok(Redirect::back())
}
