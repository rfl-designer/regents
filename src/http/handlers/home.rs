use laravel::prelude::*;

use crate::models::{Member, User};

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    let members = Member::query()
        .filter(Member::user_id.eq(user.id) & Member::removed_at.is_null())
        .order_by(Member::id)
        .get()
        .await?;
    let member = members
        .iter()
        .find(|member| Some(member.workspace_id) == user.last_workspace_id)
        .or(members.first());

    Ok(match member {
        Some(member) => Redirect::to(format!("/workspaces/{}", member.workspace_id)),
        None => Redirect::to("/workspaces/create"),
    })
}
