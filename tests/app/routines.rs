use crate::support;

use app::actions::routines::{FireError, fire_due, fire_now};
use app::models::{
    Agent, AgentSession, Channel, FiringOutcome, FiringStatus, Message, Routine, RoutineFiring, Run, RunStatus,
};
use laravel::db;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use support::world::{World, runs_of, world};

async fn firings_of(routine: &Routine) -> laravel::Result<Vec<RoutineFiring>> {
    RoutineFiring::query()
        .filter(RoutineFiring::routine_id.eq(routine.id))
        .order_by(RoutineFiring::id)
        .get()
        .await
}

async fn reload(routine: &Routine) -> laravel::Result<Routine> {
    Routine::find_or_fail(routine.id).await
}

async fn status_of(firing: &RoutineFiring) -> laravel::Result<FiringStatus> {
    let run = match firing.run_id {
        Some(id) => Some(Run::find_or_fail(id).await?),
        None => None,
    };

    Ok(FiringStatus::of(firing, run.as_ref()))
}

async fn nora_with_a_due_routine(world: &World) -> laravel::Result<(Agent, Routine)> {
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma o dia anterior.").await?;

    Ok((agent, routine))
}

#[laravel::test]
async fn a_due_routine_becomes_a_queued_run_in_a_new_thread_with_its_root_message(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (agent, routine) = nora_with_a_due_routine(&world).await?;
    let before = routine.next_at;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings.len(), 1);
    let firing = &firings[0];
    assert_eq!(
        (firing.manual, firing.outcome, firing.scheduled_at),
        (false, None, before)
    );
    assert_eq!(status_of(firing).await?, FiringStatus::Pending);

    let run = Run::find_or_fail(firing.run_id.expect("a Run")).await?;
    assert_eq!(
        (run.agent_id, run.status, run.routine_id),
        (agent.id, RunStatus::Queued, Some(routine.id))
    );
    let thread = Channel::find_or_fail(run.channel_id).await?;
    assert_eq!(thread.root_channel_id, Some(world.general.id));
    let root = Message::find_or_fail(thread.parent_message_id.expect("a root message")).await?;
    assert_eq!(
        (
            root.channel_id,
            root.routine_id,
            root.member_id,
            root.agent_id,
            root.body.as_str()
        ),
        (world.general.id, Some(routine.id), None, None, "Resuma o dia anterior.")
    );
    let session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(thread.id))
        .first_or_fail()
        .await?;
    assert_eq!((session.native_session_id, session.last_sequence), (None, 0));

    let moved = reload(&routine).await?;
    assert!(
        moved.next_at > laravel::now().timestamp(),
        "the next hour is in the future"
    );

    Ok(())
}

#[laravel::test]
async fn a_routine_that_is_not_due_or_is_paused_fires_nothing(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (agent, mut routine) = nora_with_a_due_routine(&world).await?;
    update!(routine {
        next_at: laravel::now().timestamp() + 1.hours(),
    })
    .await?;
    let mut paused = world.routine(&agent, "Outra instrução.").await?;
    update!(paused {
        paused_at: laravel::now().timestamp(),
        pause_reason: "Pausada por Ana".to_owned(),
    })
    .await?;

    fire_due().await?;

    assert_eq!(RoutineFiring::query().count().await?, 0);
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn after_three_stopped_hours_the_tick_fires_nothing_and_the_next_hour_is_in_the_future(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, mut routine) = nora_with_a_due_routine(&world).await?;
    update!(routine {
        cron: "0 * * * *".to_owned(),
        next_at: laravel::now().timestamp() - 3.hours(),
    })
    .await?;

    fire_due().await?;
    fire_due().await?;

    assert!(
        firings_of(&routine).await?.is_empty(),
        "the lost hours are not caught up, the last one neither"
    );
    let moved = reload(&routine).await?;
    let now = laravel::now().timestamp();
    assert!(
        moved.next_at > now && moved.next_at <= now + 1.hours(),
        "{}",
        moved.next_at
    );
    assert_eq!(Run::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_due_routine_with_an_open_firing_is_skipped_with_a_reason_and_creates_no_second_run(
    _app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (agent, mut routine) = nora_with_a_due_routine(&world).await?;
    fire_due().await?;
    update!(routine {
        next_at: laravel::now().timestamp() - 1.minutes(),
    })
    .await?;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    assert_eq!(firings.len(), 2);
    assert_eq!(status_of(&firings[0]).await?, FiringStatus::Pending);
    let skipped = &firings[1];
    assert_eq!((skipped.outcome, skipped.run_id), (Some(FiringOutcome::Skipped), None));
    assert_eq!(
        skipped.reason.as_deref(),
        Some("Outra execução desta Routine ainda estava pendente ou em andamento.")
    );
    assert_eq!(status_of(skipped).await?, FiringStatus::Skipped);
    assert_eq!(runs_of(&agent).await?.len(), 1);
    assert!(reload(&routine).await?.next_at > laravel::now().timestamp());

    Ok(())
}

#[laravel::test]
async fn once_the_open_run_ends_the_next_due_firing_runs_again(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (agent, mut routine) = nora_with_a_due_routine(&world).await?;
    fire_due().await?;
    let mut run = runs_of(&agent).await?.remove(0);
    update!(run {
        status: RunStatus::Completed,
    })
    .await?;
    update!(routine {
        next_at: laravel::now().timestamp() - 1.minutes(),
    })
    .await?;

    fire_due().await?;

    let firings = firings_of(&routine).await?;
    let statuses = [status_of(&firings[0]).await?, status_of(&firings[1]).await?];
    assert_eq!(statuses, [FiringStatus::Completed, FiringStatus::Pending]);
    assert_eq!(runs_of(&agent).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn the_database_refuses_a_second_open_run_of_the_same_routine(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (agent, routine) = nora_with_a_due_routine(&world).await?;
    fire_due().await?;
    let routine_id = routine.id;

    let second = Run::factory()
        .for_(Run::agent, &agent)
        .state(move |run, _| run.status(RunStatus::Running).routine_id(Some(routine_id)))
        .create()
        .await;

    let error = second.expect_err("a second queued or running Run of the Routine violates the partial unique index");
    assert!(db::is_unique_violation(&error), "{error}");

    Ok(())
}

#[laravel::test]
async fn fire_now_makes_a_manual_firing_and_is_refused_while_one_is_open(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (_, mut routine) = nora_with_a_due_routine(&world).await?;
    update!(routine {
        next_at: laravel::now().timestamp() + 5.hours(),
    })
    .await?;
    // PostgreSQL keeps microseconds; the Linux clock gives nanoseconds.
    let routine = reload(&routine).await?;

    let firing = fire_now(&routine).await?;

    assert!(firing.manual);
    assert_eq!(status_of(&firing).await?, FiringStatus::Pending);
    assert_eq!(
        reload(&routine).await?.next_at,
        routine.next_at,
        "Run now does not move the schedule"
    );
    let refused = fire_now(&routine).await.unwrap_err();
    assert!(matches!(refused, FireError::Open));
    assert_eq!(
        refused.to_string(),
        "Esta Routine já tem uma execução pendente ou em andamento."
    );
    assert_eq!(
        firings_of(&routine).await?.len(),
        1,
        "a refused Run now leaves no Firing"
    );

    Ok(())
}

#[laravel::test]
async fn the_root_message_reaches_the_client_with_the_routine_as_author_and_the_creator(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (_, routine) = nora_with_a_due_routine(&world).await?;
    fire_due().await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals(
            "conversation.messages.0.author",
            serde_json::json!({
                "type": "routine",
                "routine_id": routine.id,
                "name": "Resumo da manhã",
                "creator_name": "Ana",
            }),
        )
        .equals(
            "conversation.messages.0.body",
            serde_json::json!("Resuma o dia anterior."),
        )
        .equals("conversation.messages.0.thread.reply_count", serde_json::json!(1));

    Ok(())
}
