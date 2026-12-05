use laravel::prelude::*;

use crate::models::{Member, User};

pub async fn show(Authenticated(user): Authenticated<User>) -> laravel::Result<Redirect> {
    Ok(match home_workspace_id(&user).await? {
        Some(workspace_id) => Redirect::to(format!("/workspaces/{workspace_id}")),
        None => Redirect::to("/workspaces/create"),
    })
}

/// The last `Workspace` the `User` opened, or else the first one where they are an active `Member`.
pub async fn home_workspace_id(user: &User) -> laravel::Result<Option<i64>> {
    let members = Member::query()
        .filter(Member::user_id.eq(user.id) & Member::removed_at.is_null())
        .order_by(Member::id)
        .get()
        .await?;
    let member = members
        .iter()
        .find(|member| Some(member.workspace_id) == user.last_workspace_id)
        .or(members.first());

    Ok(member.map(|member| member.workspace_id))
}
