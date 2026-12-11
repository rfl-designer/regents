use laravel::inertia::{self, Page, props};
use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::actions::members::{MemberError, change_role, remove_member};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::invitations;
use crate::http::shell::shell_props;
use crate::models::{InvitationStatus, Member, MemberRole};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateMember {
    pub role: MemberRole,
}

pub async fn index(current: CurrentMember) -> laravel::Result<Page> {
    let mut members = Member::query()
        .with(Member::user)
        .filter(Member::workspace_id.eq(current.workspace.id) & Member::removed_at.is_null())
        .get()
        .await?;
    members.sort_by(|a, b| a.user.name.cmp(&b.user.name).then(a.id.cmp(&b.id)));
    let members: Vec<_> = members
        .iter()
        .map(|member| {
            json!({
                "id": member.id,
                "name": member.user.name,
                "role": member.role,
                "can_remove": current.member.can_remove(member),
            })
        })
        .collect();
    let sent = match current.member.can_manage_invitations() {
        true => invitations::of_workspace(current.workspace.id).await?,
        false => Vec::new(),
    };
    let pending: Vec<_> = sent
        .iter()
        .filter(|invitation| invitation.status(laravel::now()) == InvitationStatus::Pending)
        .map(|invitation| invitations::summary(&current.member, invitation))
        .collect();

    Ok(inertia::render(
        "members/Index",
        props! {
            shell => shell_props(&current).await?,
            members => members,
            pending_invitations => pending,
            can_change_roles => current.member.can_change_roles(),
        },
    ))
}

pub async fn update(
    current: CurrentMember,
    Params((_, id)): Params<(i64, i64)>,
    Valid(form): Valid<UpdateMember>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_change_roles(), 403)?;
    let target = active_member(&current, id).await?;
    change_role(&current.user, &target, form.role).await.map_err(refusal)?;

    Ok(redirect(&current))
}

pub async fn destroy(current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Redirect> {
    let target = active_member(&current, id).await?;
    laravel::abort_unless(current.member.can_remove(&target), 403)?;
    remove_member(&current.user, &target).await.map_err(refusal)?;

    Ok(match target.id == current.member.id {
        true => Redirect::to("/"),
        false => redirect(&current),
    })
}

async fn active_member(current: &CurrentMember, id: i64) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::id.eq(id) & Member::workspace_id.eq(current.workspace.id) & Member::removed_at.is_null())
        .first()
        .await?
        .or_abort(404)
}

fn refusal(error: MemberError) -> laravel::Error {
    match error {
        MemberError::Database(error) => error,
        refusal => InvalidInput::new().with("form", refusal.to_string()).into(),
    }
}

fn redirect(current: &CurrentMember) -> Redirect {
    Redirect::to(format!("/workspaces/{}/members", current.workspace.id))
}
