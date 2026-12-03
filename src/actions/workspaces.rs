use laravel::db::AnyTransaction;
use laravel::model::{create, update};

use crate::actions::channels::join_channel;
use crate::events::MembershipChanged;
use crate::models::{Channel, ChannelVisibility, Member, MemberRole, User, Workspace};

pub async fn create_workspace(tx: &mut AnyTransaction<'_>, user: &User, name: &str) -> laravel::Result<Workspace> {
    let mut workspace = create!(Workspace { name }).await?;
    let owner = create!(Member {
        workspace_id: workspace.id,
        user_id: user.id,
        role: MemberRole::Owner,
    })
    .await?;
    let general = create!(Channel {
        workspace_id: workspace.id,
        name: "geral",
        visibility: ChannelVisibility::Public,
    })
    .await?;

    join_channel(tx, &owner, &general).await?;
    update!(workspace {
        default_channel_id: general.id
    })
    .await?;
    let changed = MembershipChanged {
        workspace_id: workspace.id,
        user_id: user.id,
    };
    tx.after_commit(|| async move { changed.dispatch().await }).await?;

    Ok(workspace)
}
