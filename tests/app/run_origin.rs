use crate::support;

use app::actions::device_channel::Presence;
use app::actions::members::remove_member;
use app::actions::routines::{Draft, fire_now, update_routine};
use app::actions::run_origin::origin_member;
use app::models::{Agent, AgentSession, BoardColumn, Member, Run, RunStatus, Task, User, WaitReason};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use serde_json::json;
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

async fn online_daemon(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

/// The `run.start` the daemon receives next: the id of the `Run` and the native session it resumes.
pub(crate) async fn next_start(daemon: &mut FakeDaemon) -> (i64, Option<String>) {
    loop {
        match daemon.recv().await {
            Some(ServerMessage::RunStart {
                run_id,
                native_session_id,
                ..
            }) => return (run_id, native_session_id),
            Some(_) => {}
            None => panic!("expected run.start"),
        }
    }
}

/// The daemon reports the native `session` of the `Run`, its final `text` and its end.
pub(crate) async fn finish(daemon: &mut FakeDaemon, run_id: i64, session: &str, text: &str) {
    let events = [
        RunEvent::Started {
            native_session_id: session.to_owned(),
        },
        RunEvent::PartOpened {
            index: 0,
            part: Part::Text { text: String::new() },
        },
        RunEvent::PartClosed {
            index: 0,
            part: Part::Text { text: text.to_owned() },
        },
        RunEvent::Finished {
            result: FinishResult::Completed,
            exit_code: Some(0),
            error: None,
            tokens: Tokens {
                input: 1,
                cache_write: 0,
                cache_read: 0,
                output: 1,
            },
            stderr: None,
        },
    ];
    for (index, event) in events.into_iter().enumerate() {
        daemon
            .send(DaemonMessage::Event {
                run_id,
                sequence: index as i64 + 1,
                event,
            })
            .await;
    }
    loop {
        match daemon.recv().await {
            Some(ServerMessage::Ack { sequence: 4, .. }) => return,
            Some(_) => {}
            None => panic!("the daemon waited for the ack"),
        }
    }
}

/// A second `Member` in `general`, with the `User` that acts for them.
async fn second_member(world: &World) -> laravel::Result<(User, Member)> {
    let (inside, _) = world.other_members().await?;
    let member = Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id) & Member::user_id.eq(inside.id))
        .first_or_fail()
        .await?;

    Ok((inside, member))
}

async fn session_keys(agent: &Agent, channel_id: i64) -> laravel::Result<Vec<i64>> {
    Ok(AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(channel_id))
        .order_by(AgentSession::origin_member_id)
        .get()
        .await?
        .into_iter()
        .map(|session| session.origin_member_id)
        .collect())
}

/// Scenario 6: the author of the Mention is the origin, and a chain an ordinary `Agent` continues keeps it.
#[laravel::test]
async fn a_mention_and_a_chain_take_the_member_who_started(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let nora = world.agent("nora", "/r").await?;
    let mut daemon = online_daemon(&world).await;

    world
        .say(&app, &world.general, "@nora peça ao maestro")
        .await
        .assert_status(201);
    let (nora_run, _) = next_start(&mut daemon).await;
    assert_eq!(
        Run::find_or_fail(nora_run).await?.origin_member_id,
        Some(world.member.id)
    );
    finish(&mut daemon, nora_run, "s-nora", "@maestro organize o board").await;

    let chained = runs_of(&maestro).await?.remove(0);
    assert_eq!(
        chained.origin_member_id,
        Some(world.member.id),
        "a chain keeps the origin"
    );
    assert_eq!(chained.cascade_id, Some(nora_run));
    assert_eq!(runs_of(&nora).await?.len(), 1);

    Ok(())
}

/// Scenario 7: the creator of the `Routine`; a `Firing` queued before the creator left has no origin.
#[laravel::test]
async fn a_firing_takes_the_creator_and_a_removed_creator_is_none(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (_, bia) = second_member(&world).await?;
    let mut routine = world.routine(&maestro, "Resuma a semana.").await?;
    update!(routine {
        creator_member_id: bia.id
    })
    .await?;

    fire_now(&routine).await.expect("the Routine fires");
    let run = runs_of(&maestro).await?.remove(0);
    assert_eq!(run.origin_member_id, Some(bia.id));
    assert_eq!(origin_member(&run).await?.map(|member| member.id), Some(bia.id));

    remove_member(&world.owner, &bia).await.expect("Bia leaves");
    assert!(origin_member(&run).await?.is_none(), "a removed Member is no origin");

    Ok(())
}

/// An `Owner` who edits Bia's `Routine` is the origin of its `Firing`s: nobody fires with the reach of another `Member`.
#[laravel::test]
async fn a_firing_of_an_edited_routine_takes_the_editor(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (_, bia) = second_member(&world).await?;
    let mut routine = world.routine(&maestro, "Resuma a semana.").await?;
    update!(routine {
        creator_member_id: bia.id
    })
    .await?;
    let draft = Draft {
        name: &routine.name,
        instruction: "Resuma o #rh.",
        agent_id: routine.agent_id,
        channel_id: routine.channel_id,
        cron: &routine.cron,
    };
    let edited = update_routine(&world.owner, &world.member, &routine, &draft)
        .await
        .expect("the Owner edits the Routine");

    fire_now(&edited).await.expect("the Routine fires");
    let run = runs_of(&maestro).await?.remove(0);
    assert_eq!(run.origin_member_id, Some(world.member.id));

    Ok(())
}

/// Scenario 7a: B retries a `Run` of the `Maestro` that A asked for: the retry has B as its origin and B's `Session`.
#[laravel::test]
async fn a_retry_takes_the_member_who_asked_for_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (bia_user, bia) = second_member(&world).await?;
    world
        .say(&app, &world.general, "@maestro crie o canal")
        .await
        .assert_status(201);
    let mut first = runs_of(&maestro).await?.remove(0);
    update!(first {
        status: RunStatus::Failed
    })
    .await?;

    app.post(format!(
        "{}/runs/{}/retries",
        world.channel_url(&world.general),
        first.id
    ))
    .acting_as(&bia_user)
    .json(json!({}))
    .await
    .assert_status(201);

    let retried = runs_of(&maestro).await?.remove(1);
    assert_eq!(retried.origin_member_id, Some(bia.id));
    assert_eq!(
        session_keys(&maestro, world.general.id).await?,
        vec![world.member.id, bia.id]
    );

    Ok(())
}

/// Scenario 8a: two `Member`s each get their own `Session`; the same `Member` again resumes theirs. Scenario 21c too:
/// the `Run` of B waits for the one of A and starts in the `Session` of B.
#[laravel::test]
async fn each_member_has_a_session_of_their_own_with_the_maestro(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (bia_user, bia) = second_member(&world).await?;
    let mut daemon = online_daemon(&world).await;

    world.say(&app, &world.general, "@maestro um").await.assert_status(201);
    let (first, resumed) = next_start(&mut daemon).await;
    assert_eq!(resumed, None);
    world
        .say_as(&app, &bia_user, &world.general, "@maestro dois", laravel::str::uuid())
        .await
        .assert_status(201);
    let runs = runs_of(&maestro).await?;
    assert_eq!(runs.len(), 2, "B's Mention does not merge into A's Run");
    // Another `Session`, so not `SessionBusy`: B waits for the root that the `Run` of A holds.
    assert_eq!(
        (runs[1].origin_member_id, runs[1].wait_reason),
        (Some(bia.id), Some(WaitReason::RootBusy))
    );

    finish(&mut daemon, first, "s-ana", "Feito.").await;
    let (second, resumed) = next_start(&mut daemon).await;
    assert_eq!(second, runs[1].id);
    assert_eq!(resumed, None, "B does not resume the native session of A");
    finish(&mut daemon, second, "s-bia", "Feito.").await;

    world
        .say(&app, &world.general, "@maestro três")
        .await
        .assert_status(201);
    let (_, resumed) = next_start(&mut daemon).await;
    assert_eq!(resumed.as_deref(), Some("s-ana"), "A resumes their own Session");
    assert_eq!(
        session_keys(&maestro, world.general.id).await?,
        vec![world.member.id, bia.id]
    );

    Ok(())
}

/// An ordinary `Agent` keeps one `Session` per scope and merges the Mentions of two `Member`s.
#[laravel::test]
async fn an_ordinary_agent_keeps_one_session_and_merges_the_mentions(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let nora = world.agent("nora", "/r").await?;
    let (bia_user, _) = second_member(&world).await?;

    world.say(&app, &world.general, "@nora um").await.assert_status(201);
    world
        .say_as(&app, &bia_user, &world.general, "@nora dois", laravel::str::uuid())
        .await
        .assert_status(201);

    let merged = runs_of(&nora).await?;
    assert_eq!(merged.len(), 1, "the second Mention merges");
    assert_eq!(session_keys(&nora, world.general.id).await?, vec![0]);
    assert_eq!(
        merged[0].origin_member_id, None,
        "a chain from a Run of two Members has no origin"
    );

    Ok(())
}

/// Scenario 26a: the `Maestro` as the `Agent` of a `Column` takes the `Member` who put the `Task` there.
#[laravel::test]
async fn the_maestro_in_a_column_takes_the_member_who_moved_the_task(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let url = |rest: &str| format!("{}/{rest}", world.channel_url(&world.general));
    app.post(url("board"))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let done = BoardColumn::query()
        .filter(BoardColumn::name.eq("Done"))
        .first_or_fail()
        .await?;
    app.post(url("columns"))
        .acting_as(&world.owner)
        .json(json!({ "name": "Organização", "kind": "agent", "agent_id": maestro.id, "instruction": "Organize.", "next_column_id": done.id, "position": 1 }))
        .await
        .assert_redirect();
    let column = BoardColumn::query()
        .filter(BoardColumn::name.eq("Organização"))
        .first_or_fail()
        .await?;

    app.post(url("tasks"))
        .acting_as(&world.owner)
        .json(json!({ "column_id": column.id, "title": "Planejar", "description": "O plano do trimestre." }))
        .await
        .assert_redirect();

    let task = Task::query().filter(Task::title.eq("Planejar")).first_or_fail().await?;
    let run = runs_of(&maestro).await?.remove(0);
    assert_eq!(run.channel_id, task.channel_id);
    assert_eq!(run.origin_member_id, Some(world.member.id));

    Ok(())
}

/// Scenario 7b: A resets the `Session` of the `Maestro` in `general`; the `Session` of B stays.
#[laravel::test]
async fn a_member_resets_only_their_own_session_of_the_maestro(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (_, bia) = second_member(&world).await?;
    for (member, session) in [(world.member.id, "s-ana"), (bia.id, "s-bia")] {
        let mut row = create!(AgentSession {
            agent_id: maestro.id,
            channel_id: world.general.id,
            native_session_id: session,
        })
        .await?;
        update!(row {
            origin_member_id: member
        })
        .await?;
    }
    let reset_url = format!("{}/agents/{}/session", world.channel_url(&world.general), maestro.id);

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.session_agent_ids", json!([maestro.id]));
    app.delete(&reset_url).acting_as(&world.owner).await;

    let sessions = AgentSession::query()
        .filter(AgentSession::agent_id.eq(maestro.id))
        .order_by(AgentSession::origin_member_id)
        .get()
        .await?;
    let natives: Vec<Option<String>> = sessions
        .iter()
        .map(|session| session.native_session_id.clone())
        .collect();
    assert_eq!(natives, vec![None, Some("s-bia".to_owned())]);

    Ok(())
}

/// The "Reiniciar" menu lists the `Maestro` only for the `Member` who has a `Session` with it.
#[laravel::test]
async fn the_reset_menu_shows_the_maestro_only_with_a_session_of_ones_own(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.bind_maestro().await?;
    let (bia_user, bia) = second_member(&world).await?;
    let mut row = create!(AgentSession {
        agent_id: maestro.id,
        channel_id: world.general.id,
        native_session_id: "s-bia",
    })
    .await?;
    update!(row {
        origin_member_id: bia.id
    })
    .await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("conversation.session_agent_ids", json!([]));
    app.get(world.channel_url(&world.general))
        .acting_as(&bia_user)
        .await
        .assert_inertia()
        .equals("conversation.session_agent_ids", json!([maestro.id]));

    Ok(())
}
