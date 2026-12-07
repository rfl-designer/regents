mod support;

use std::time::Duration;

use app::actions::channel_agents::remove_agent;
use app::actions::runs::apply;
use app::models::{Member, Message, Run, RunStatus, Workspace};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::{event, task};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use support::world::{World, world};

/// No `refresh_database`: each test runs in one transaction there, and the two writers need their own pool
/// connections. This uses the migrated database of `DATABASE_URL`.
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

/// `a` finishes with "@b" while `removed` leaves the `Channel`: both end, with no `Run` of `b` left active.
async fn finish_while_removing(removed: &'static str) -> laravel::Result<()> {
    let _events = event::fake();
    let world = world().await?;
    let a = world.agent("a", "/r/a").await?;
    let b = world.agent("b", "/r/b").await?;
    let mut general = world.general.clone();
    update!(general { last_sequence: 1 }).await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: a.id,
        sequence: 1,
        body: "",
    })
    .await?;
    let running = create!(Run {
        agent_id: a.id,
        channel_id: world.general.id,
        message_id: reply.id,
        status: RunStatus::Running,
        agent_name: "a",
        device_name: "mac-da-ana",
        cli: a.cli,
        triggered_at: laravel::now(),
        started_at: laravel::now(),
    })
    .await?;

    let (device, channel, leaving) = (world.device.clone(), world.general.clone(), [a.clone(), b.clone()]);
    let leaving = leaving
        .into_iter()
        .find(|agent| agent.name == removed)
        .expect("an agent");
    let (run_id, b_id) = (running.id, b.id);
    let checked = task::spawn(async move {
        // Two parked connections, so neither call waits to open one while the other commits.
        let (warm_a, warm_b) = tokio::join!(Run::query().count(), Run::query().count());
        warm_a?;
        warm_b?;
        let mut live = Default::default();
        let text = Part::Text {
            text: "Pronto. @b confira.".to_owned(),
        };
        apply(
            &device,
            &mut live,
            run_id,
            1,
            RunEvent::PartClosed { index: 0, part: text },
        )
        .await?;
        let finished = RunEvent::Finished {
            result: FinishResult::Completed,
            exit_code: Some(0),
            error: None,
            tokens: Tokens {
                input: 1,
                cache_write: 0,
                cache_read: 0,
                output: 1,
            },
        };

        let both = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(
                apply(&device, &mut live, run_id, 2, finished),
                remove_agent(&channel, &leaving)
            )
        })
        .await
        .expect("finishing and removing an Agent must not deadlock");
        both.0?;
        both.1?;

        let active = Run::query()
            .filter(Run::agent_id.eq(b_id) & Run::status.is_in([RunStatus::Queued, RunStatus::Running]))
            .count()
            .await?;
        assert!(
            removed == "a" || active == 0,
            "the run of the removed b is stopped or never queued"
        );

        laravel::Result::Ok(())
    })
    .await;

    checked_then_deleted(checked, world).await
}

#[laravel::test(app = shared_database)]
async fn a_finished_run_and_the_removal_of_the_mentioned_agent_end_without_a_deadlock(
    _app: Application,
) -> laravel::Result<()> {
    finish_while_removing("b").await
}

#[laravel::test(app = shared_database)]
async fn a_finished_run_and_the_removal_of_its_own_agent_end_without_a_deadlock(
    _app: Application,
) -> laravel::Result<()> {
    finish_while_removing("a").await
}
