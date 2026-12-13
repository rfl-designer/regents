use laravel::prelude::*;
use laravel::validation::InvalidInput;

use crate::actions::channel_roots;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::channels;
use crate::models::{ConversationKind, Device, DeviceGrant};

#[laravel::input]
#[validate(authenticated)]
pub struct UpdateChannelRoot {
    #[validate(max_length(4096).message("A pasta tem até 4096 caracteres."))]
    pub folder: String,
}

pub async fn update(
    current: CurrentMember,
    Params((_, channel_id, device_id)): Params<(i64, i64, i64)>,
    Valid(form): Valid<UpdateChannelRoot>,
) -> laravel::Result<Redirect> {
    save(current, channel_id, device_id, Some(form.folder)).await
}

pub async fn destroy(
    current: CurrentMember,
    Params((_, channel_id, device_id)): Params<(i64, i64, i64)>,
) -> laravel::Result<Redirect> {
    save(current, channel_id, device_id, None).await
}

async fn save(
    current: CurrentMember,
    channel_id: i64,
    device_id: i64,
    folder: Option<String>,
) -> laravel::Result<Redirect> {
    laravel::abort_unless(current.member.can_manage_agents(), 403)?;
    let channel = current.participating_channel(channel_id).await?;
    laravel::abort_unless(channel.kind == ConversationKind::Channel, 404)?;
    let grants = DeviceGrant::query()
        .filter(
            DeviceGrant::device_id.eq(device_id)
                & DeviceGrant::workspace_id.eq(current.workspace.id)
                & DeviceGrant::revoked_at.is_null(),
        )
        .get()
        .await?;
    laravel::abort_if(grants.is_empty(), 404)?;
    let device = Device::find_or_fail(device_id).await?;

    match channel_roots::set(&current.user, &channel, &device, folder).await? {
        Ok(_) => Ok(channels::redirect(current.workspace.id, channel.id)),
        Err(refusal) => Err(InvalidInput::new().with("folder", refusal.to_string()).into()),
    }
}
