use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;

pub async fn show(mut current: CurrentMember, Params((_, id)): Params<(i64, i64)>) -> laravel::Result<Page> {
    let (channel, is_participant) = current.visible_channel(id).await?;

    let (user, member) = (&mut current.user, &mut current.member);
    update!(user {
        last_workspace_id: current.workspace.id
    })
    .await?;
    update!(member {
        last_channel_id: channel.id
    })
    .await?;

    Ok(inertia::render(
        "channels/Show",
        props! {
            shell => shell_props(&current).await?,
            conversation => json!({
                "channel": {
                    "id": channel.id,
                    "name": channel.name,
                    "visibility": channel.visibility,
                    "is_participant": is_participant,
                },
                "messages": [],
                "has_older": false,
                "read_marker": null,
            }),
        },
    ))
}

pub fn redirect(workspace_id: i64, channel_id: i64) -> Redirect {
    Redirect::to(format!("/workspaces/{workspace_id}/channels/{channel_id}"))
}
