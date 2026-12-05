use laravel::db;
use laravel::inertia::{self, Page, props};
use laravel::prelude::*;

use crate::actions::workspaces::create_workspace;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::http::shell::shell_props;
use crate::models::{Member, User};

#[laravel::input]
#[validate(authenticated)]
pub struct StoreWorkspace {
    #[validate(
        required.message("Informe o nome do Workspace."),
        max_length(80).message("O nome tem no máximo 80 caracteres."),
    )]
    pub name: String,
}

pub async fn create(Authenticated(user): Authenticated<User>) -> laravel::Result<Page> {
    let has_workspace = Member::query()
        .filter(Member::user_id.eq(user.id) & Member::removed_at.is_null())
        .exists()
        .await?;

    Ok(inertia::render(
        "workspaces/Create",
        props! { has_workspace => has_workspace },
    ))
}

pub async fn store(
    Authenticated(user): Authenticated<User>,
    Valid(form): Valid<StoreWorkspace>,
) -> laravel::Result<Redirect> {
    let workspace = db::transaction(async |tx| create_workspace(tx, &user, &form.name).await).await?;
    let general = workspace.default_channel_id.or_abort(500)?;

    Ok(channels::redirect(workspace.id, general))
}

pub async fn show(current: CurrentMember) -> laravel::Result<Response> {
    for channel in [current.member.last_channel_id, current.workspace.default_channel_id]
        .into_iter()
        .flatten()
    {
        if current.participates(channel).await? {
            return Ok(channels::redirect(current.workspace.id, channel).into_response());
        }
    }

    Ok(inertia::render("workspaces/Show", props! { shell => shell_props(&current).await? }).into_response())
}
