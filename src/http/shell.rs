use serde::Serialize;

use crate::actions::read_markers::unread_counts;
use crate::http::current_member::CurrentMember;
use crate::models::{Channel, ChannelParticipant, ChannelVisibility, Member, MemberRole, Workspace};

#[derive(Serialize)]
pub struct Shell {
    workspace: WorkspaceItem,
    workspaces: Vec<WorkspaceItem>,
    member: MemberItem,
    channels: Vec<ChannelItem>,
}

#[derive(Serialize)]
struct WorkspaceItem {
    id: i64,
    name: String,
}

#[derive(Serialize)]
struct MemberItem {
    id: i64,
    name: String,
    role: MemberRole,
}

#[derive(Serialize)]
struct ChannelItem {
    id: i64,
    name: String,
    visibility: ChannelVisibility,
    unread_count: i64,
}

impl From<Workspace> for WorkspaceItem {
    fn from(workspace: Workspace) -> Self {
        Self {
            id: workspace.id,
            name: workspace.name,
        }
    }
}

pub async fn shell_props(current: &CurrentMember) -> laravel::Result<Shell> {
    let workspaces = Workspace::query()
        .has_where(
            Workspace::members,
            Member::user_id.eq(current.user.id) & Member::removed_at.is_null(),
        )
        .order_by(Workspace::id)
        .get()
        .await?;
    let channels = Channel::query()
        .has_where(
            Channel::participants,
            ChannelParticipant::member_id.eq(current.member.id),
        )
        .order_by(Channel::name)
        .get()
        .await?;
    let unread = unread_counts(current.member.id).await?;

    Ok(Shell {
        workspace: current.workspace.clone().into(),
        workspaces: workspaces.into_iter().map(Into::into).collect(),
        member: MemberItem {
            id: current.member.id,
            name: current.user.name.clone(),
            role: current.member.role,
        },
        channels: channels
            .into_iter()
            .map(|channel| ChannelItem {
                id: channel.id,
                name: channel.name,
                visibility: channel.visibility,
                unread_count: unread.get(&channel.id).copied().unwrap_or(0),
            })
            .collect(),
    })
}
