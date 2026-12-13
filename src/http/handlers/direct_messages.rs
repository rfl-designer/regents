use laravel::prelude::*;
use laravel::validation::InvalidInput;
use serde_json::json;

use crate::actions::direct_messages::{DirectTarget, agent_directs, open_direct_message};
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::models::{Agent, Device, DeviceGrant, Member};

#[laravel::input]
#[validate(authenticated)]
pub struct OpenDirectMessage {
    pub member_id: Option<i64>,
    pub agent_id: Option<i64>,
}

/// The people the `Member` may open a `DirectMessage` with, and the `Agent`s of the `Workspace`, each with its `DirectMessage` when it is open.
pub async fn create(current: CurrentMember) -> laravel::Result<Response> {
    let members = Member::query()
        .with(Member::user)
        .filter(
            Member::workspace_id.eq(current.workspace.id)
                & Member::removed_at.is_null()
                & Member::id.ne(current.member.id),
        )
        .get()
        .await?;
    let mut members: Vec<(i64, String)> = members
        .into_iter()
        .map(|member| (member.id, member.user.name.clone()))
        .collect();
    members.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));

    let mut agents = Agent::query()
        .with(Agent::device_grant.with(DeviceGrant::device.with(Device::user)))
        .filter(Agent::workspace_id.eq(current.workspace.id) & Agent::active())
        .get()
        .await?;
    agents.sort_by(|a, b| a.name.cmp(&b.name));
    let opened = agent_directs(&current.member).await?;

    Ok(Json(json!({
        "members": members.into_iter().map(|(id, name)| json!({ "id": id, "name": name })).collect::<Vec<_>>(),
        "agents": agents.iter().map(|agent| {
            let device = agent.device_grant.as_ref().map(|grant| &grant.device);
            json!({
                "id": agent.id,
                "name": agent.name,
                "kit": agent.kit(),
                "paused": agent.is_paused(),
                "device_name": device.map(|device| &device.name),
                "owner_name": device.map(|device| &device.user.name),
                "direct_message_id": opened.get(&agent.id),
            })
        }).collect::<Vec<_>>(),
    }))
    .into_response())
}

pub async fn store(current: CurrentMember, Valid(form): Valid<OpenDirectMessage>) -> laravel::Result<Redirect> {
    let target = match (form.member_id, form.agent_id) {
        (Some(member_id), None) => {
            if member_id == current.member.id {
                return Err(InvalidInput::new().with("target", "Escolha outra pessoa.").into());
            }
            DirectTarget::Member(
                Member::query()
                    .filter(
                        Member::id.eq(member_id)
                            & Member::workspace_id.eq(current.workspace.id)
                            & Member::removed_at.is_null(),
                    )
                    .first()
                    .await?
                    .or_abort(404)?,
            )
        }
        (None, Some(agent_id)) => DirectTarget::Agent(current.agent(agent_id).await?),
        _ => {
            return Err(InvalidInput::new()
                .with("target", "Escolha uma pessoa ou um Agent.")
                .into());
        }
    };

    let direct = open_direct_message(&current.member, target).await?;

    Ok(channels::redirect(current.workspace.id, direct.id))
}
