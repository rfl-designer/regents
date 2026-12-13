use laravel::db::{self, AnyTransaction};
use laravel::model::{create, update};

use crate::actions::audit_events::Actor;
use crate::actions::channels::join_channel;
use crate::actions::maestro::{MaestroError, ensure_maestro};
use crate::actions::routines::next_after;
use crate::events::MembershipChanged;
use crate::models::{Channel, ChannelVisibility, Member, MemberRole, Routine, User, Workspace};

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
    ensure_maestro(tx, &workspace, Actor::User(user))
        .await
        .map_err(|error| match error {
            MaestroError::Database(error) => error,
            refusal => laravel::Error::msg(refusal.to_string()),
        })?;
    let changed = MembershipChanged {
        workspace_id: workspace.id,
        user_id: user.id,
    };
    tx.after_commit(|| async move { changed.dispatch().await }).await?;

    Ok(workspace)
}

/// Moves the `Workspace` to `timezone`: the windows of the `Budget`s turn there from now on, and each active `Routine`
/// goes to the first hour of its cron in it after now. A paused one gets its hour when it resumes.
pub async fn change_timezone(workspace: &Workspace, timezone: &str) -> laravel::Result<()> {
    db::transaction(async |_| {
        let mut workspace = Workspace::query()
            .filter(Workspace::id.eq(workspace.id))
            .lock_for_update()
            .first_or_fail()
            .await?;
        update!(workspace {
            timezone: timezone.to_owned()
        })
        .await?;
        let now = laravel::now().timestamp();
        let routines = Routine::query()
            .filter(Routine::workspace_id.eq(workspace.id) & Routine::paused_at.is_null())
            .order_by(Routine::id)
            .lock_for_update()
            .get()
            .await?;
        for mut routine in routines {
            // A cron that no longer parses keeps its hour: the tick pauses it with the reason.
            if let Ok(next_at) = next_after(&routine.cron, timezone, now) {
                update!(routine { next_at: next_at }).await?;
            }
        }

        Ok(())
    })
    .await
}
