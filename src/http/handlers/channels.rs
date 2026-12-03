use laravel::inertia::{self, Page, props};
use laravel::model::update;
use laravel::prelude::*;
use serde_json::json;

use crate::http::current_member::CurrentMember;
use crate::http::shell::shell_props;
use crate::models::{Message, MessagePage, ReadMarker};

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

    let (page, read_marker) = match is_participant {
        true => (
            MessagePage::before(channel.id, None).await?,
            read_marker(current.member.id, channel.id).await?,
        ),
        false => (MessagePage::default(), serde_json::Value::Null),
    };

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
                "messages": page.messages,
                "has_older": page.has_older,
                "read_marker": read_marker,
            }),
        },
    ))
}

async fn read_marker(member_id: i64, channel_id: i64) -> laravel::Result<serde_json::Value> {
    let sequence = ReadMarker::query()
        .filter(ReadMarker::member_id.eq(member_id) & ReadMarker::channel_id.eq(channel_id))
        .first()
        .await?
        .and_then(|marker| marker.last_read_sequence);
    let message_id = match sequence {
        Some(sequence) => Message::query()
            .filter(Message::channel_id.eq(channel_id) & Message::sequence.eq(sequence))
            .first()
            .await?
            .map(|message| message.id),
        None => None,
    };

    Ok(json!({ "sequence": sequence, "message_id": message_id }))
}

pub fn redirect(workspace_id: i64, channel_id: i64) -> Redirect {
    Redirect::to(format!("/workspaces/{workspace_id}/channels/{channel_id}"))
}
