mod support;

use std::time::Duration;

use app::actions::routines::{fire_due, fire_now};
use app::models::{Member, Routine, RoutineFiring, Run, RunStatus, Workspace};
use laravel::task;
use laravel::testing::prelude::*;
use support::world::{World, world};

/// No `refresh_database`: each test runs in one transaction there, and the writers need their own pool connections.
fn shared_database() -> Application {
    app::configure().for_testing(env!("CARGO_MANIFEST_DIR")).create()
}

/// A spawned task turns a failed assertion into an error, so the rows are deleted before it panics again.
async fn checked_then_deleted(
    checked: Result<laravel::Result<()>, tokio::task::JoinError>,
    world: World,
) -> laravel::Result<()> {
    Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id))
        .delete()
        .await?;
    Workspace::find_or_fail(world.workspace.id).await?.delete().await?;
    world.owner.delete().await?;

    checked.unwrap_or_else(|failure| std::panic::resume_unwind(failure.into_panic()))
}

async fn open_runs(routine: &Routine) -> laravel::Result<u64> {
    Run::query()
        .filter(Run::routine_id.eq(routine.id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
        .count()
        .await
}

#[laravel::test(app = shared_database)]
async fn two_ticks_at_once_create_one_firing_and_one_run(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;

    let routine_for_task = routine.clone();
    let checked = task::spawn(async move {
        // Two parked connections, so neither tick waits to open one while the other holds the lock.
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;

        let both = tokio::time::timeout(Duration::from_secs(10), async { tokio::join!(fire_due(), fire_due()) })
            .await
            .expect("two ticks must not deadlock");
        both.0?;
        both.1?;

        let firings = RoutineFiring::query()
            .filter(RoutineFiring::routine_id.eq(routine_for_task.id))
            .count()
            .await?;
        assert_eq!((firings, open_runs(&routine_for_task).await?), (1, 1));

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world).await
}

#[laravel::test(app = shared_database)]
async fn a_tick_and_run_now_at_once_leave_one_open_run(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma.").await?;

    let (routine_for_task, member) = (routine.clone(), world.member.clone());
    let checked = task::spawn(async move {
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;

        let both = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(fire_due(), fire_now(&routine_for_task, &member))
        })
        .await
        .expect("a tick and Run now must not deadlock");
        both.0?;
        let _ = both.1;

        assert_eq!(open_runs(&routine_for_task).await?, 1);

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world).await
}
