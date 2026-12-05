use laravel::inertia::{self, Page, props};
use laravel::model::{create, update};
use laravel::prelude::*;
use laravel::time::ToSpan;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{Invitation, InvitationRole, InvitationStatus, Member};
use crate::support::tokens::token_hash;

#[laravel::input]
#[validate(authenticated)]
pub struct StoreInvitation {
    pub role: InvitationRole,
}

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    laravel::abort_unless(current.member.can_manage_invitations(), 403)?;
    let now = laravel::now();
    let invitations: Vec<_> = Invitation::query()
        .with(Invitation::created_by.with(Member::user))
        .filter(Invitation::workspace_id.eq(current.workspace.id))
        .order_by(Invitation::id.desc())
        .get()
        .await?
        .iter()
        .map(|invitation| {
            json!({
                "id": invitation.id,
                "role": invitation.role,
                "created_by": invitation.created_by.user.name,
                "status": invitation.status(now.clone()),
                "expires_at": invitation.expires_at,
            })
        })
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

pub async fn store(current: CurrentMember, Valid(form): Valid<StoreInvitation>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_invite_as(form.role), 403)?;
    let token = laravel::str::random(43);
    create!(Invitation {
        workspace_id: current.workspace.id,
        role: form.role,
        created_by_member_id: current.member.id,
        token_hash: token_hash(&token),
        expires_at: laravel::now() + Invitation::LIFETIME_DAYS.days(),
    })
    .await?;
    inertia::flash("invitation_link", laravel::url::to(&format!("/invitations/{token}")))?;

    Ok(redirect(&current))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_invitations(), 403)?;
    let mut invitation = Invitation::query()
        .filter(Invitation::id.eq(id) & Invitation::workspace_id.eq(current.workspace.id))
        .first()
        .await?
        .or_abort(404)?;
    if invitation.status(laravel::now()) != InvitationStatus::Pending {
        return Err(InvalidInput::new()
            .with("form", "Este convite não está mais pendente.")
            .into());
    }
    update!(invitation {
        revoked_at: laravel::now()
    })
    .await?;

    Ok(redirect(&current))
}

fn redirect(current: &CurrentMember) -> Redirect {
    Redirect::to(format!("/workspaces/{}/invitations", current.workspace.id))
}
