use crate::support;

use app::actions::device_channel::Presence;
use app::models::{Agent, ApprovalRequest, BoardColumn, Message, Run, RunStatus, Task, WaitReason};
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, RejectReason, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, RunEvent};
use serde_json::json;
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

struct Yard {
    world: World,
    done: i64,
}

struct Started {
    run_id: i64,
    task_id: Option<i64>,
}

async fn yard(app: &Application) -> laravel::Result<Yard> {
    let world = world().await?;
    let url = format!("{}/board", world.channel_url(&world.general));
    app.post(url)
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let done = BoardColumn::query()
        .filter(BoardColumn::name.eq("Done"))
        .first_or_fail()
        .await?
        .id;

    Ok(Yard { world, done })
}

impl Yard {
    /// The `Column` where `agent` answers for the `Task`.
    async fn column_of(&self, app: &Application, agent: &Agent) -> laravel::Result<i64> {
        let name = format!("Etapa {}", agent.name);
        let url = format!("{}/columns", self.world.channel_url(&self.world.general));
        app.post(url)
            .acting_as(&self.world.owner)
            .json(json!({
                "name": name, "kind": "agent", "agent_id": agent.id, "instruction": "Faça.",
                "next_column_id": self.done, "position": 1,
            }))
            .await
            .assert_redirect();

        Ok(BoardColumn::query()
            .filter(BoardColumn::name.eq(name))
            .first_or_fail()
            .await?
            .id)
    }

    async fn task(&self, app: &Application, column_id: i64, title: &str) -> laravel::Result<Task> {
        let url = format!("{}/tasks", self.world.channel_url(&self.world.general));
        app.post(url)
            .acting_as(&self.world.owner)
            .json(json!({ "column_id": column_id, "title": title, "description": "Escreva ola.txt" }))
            .await
            .assert_redirect();

        Task::query().filter(Task::title.eq(title)).first_or_fail().await
    }

    async fn mention(&self, app: &Application, task: &Task, body: &str) {
        app.post(format!(
            "/workspaces/{}/channels/{}/messages",
            self.world.workspace.id, task.channel_id
        ))
        .acting_as(&self.world.owner)
        .json(json!({ "body": body, "client_id": laravel::str::uuid() }))
        .await
        .assert_status(201);
    }

    async fn daemon(&self, protocol: &str) -> FakeDaemon {
        let mut daemon = FakeDaemon::connect(&self.world.device, Presence::default());
        daemon.send(FakeDaemon::hello_with_protocol(protocol)).await;
        daemon.recv().await.expect("the server welcomes the daemon");

        daemon
    }
}

async fn started(daemon: &mut FakeDaemon) -> Started {
    match daemon.recv().await {
        Some(ServerMessage::RunStart { run_id, task_id, .. }) => Started { run_id, task_id },
        other => panic!("expected run.start, got {other:?}"),
    }
}

async fn run_of(agent: &Agent) -> laravel::Result<Run> {
    Ok(support::world::runs_of(agent).await?.remove(0))
}

async fn waiting(run: &Run) -> laravel::Result<(RunStatus, Option<WaitReason>)> {
    let run = Run::find_or_fail(run.id).await?;

    Ok((run.status, run.wait_reason))
}

async fn send(daemon: &mut FakeDaemon, run_id: i64, sequence: i64, event: RunEvent) {
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence,
            event,
        })
        .await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence }),);
}

fn workdir(root: &str, stale_base: bool) -> RunEvent {
    RunEvent::Workdir {
        root: root.to_owned(),
        stale_base,
    }
}

async fn notices_of(task: &Task) -> laravel::Result<Vec<String>> {
    Ok(Message::query()
        .filter(Message::channel_id.eq(task.channel_id))
        .order_by(Message::sequence)
        .get()
        .await?
        .into_iter()
        .map(|message| message.body)
        .collect())
}

#[laravel::test]
async fn runs_of_different_tasks_on_one_root_start_together_on_a_2_6_device(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, b) = (yard.world.agent("a", "/r").await?, yard.world.agent("b", "/r").await?);
    let (first, second) = (yard.column_of(&app, &a).await?, yard.column_of(&app, &b).await?);
    let mut daemon = yard.daemon("2.6").await;
    let task_a = yard.task(&app, first, "A").await?;
    let task_b = yard.task(&app, second, "B").await?;

    let (one, two) = (started(&mut daemon).await, started(&mut daemon).await);

    assert_eq!((one.task_id, two.task_id), (Some(task_a.id), Some(task_b.id)));
    for agent in [&a, &b] {
        let run = run_of(agent).await?;
        assert_eq!(
            (run.status, run.device_id),
            (RunStatus::Running, Some(yard.world.device.id))
        );
    }

    Ok(())
}

#[laravel::test]
async fn on_a_2_5_device_the_second_task_waits_and_no_run_start_has_a_task_id(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, b) = (yard.world.agent("a", "/r").await?, yard.world.agent("b", "/r").await?);
    let (first, second) = (yard.column_of(&app, &a).await?, yard.column_of(&app, &b).await?);
    let mut daemon = yard.daemon("2.5").await;
    yard.task(&app, first, "A").await?;
    yard.task(&app, second, "B").await?;

    assert_eq!(started(&mut daemon).await.task_id, None);

    assert_eq!(
        waiting(&run_of(&b).await?).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );

    Ok(())
}

#[laravel::test]
async fn a_chat_run_and_a_task_run_share_a_root_but_two_chat_runs_do_not(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, chat, other) = (
        yard.world.agent("a", "/r").await?,
        yard.world.agent("chat", "/r").await?,
        yard.world.agent("other", "/r").await?,
    );
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    yard.task(&app, column, "A").await?;
    yard.world
        .say(&app, &yard.world.general, "@chat oi")
        .await
        .assert_status(201);
    yard.world
        .say(&app, &yard.world.general, "@other oi")
        .await
        .assert_status(201);

    let (task_run, chat_run) = (started(&mut daemon).await, started(&mut daemon).await);

    assert_eq!((task_run.task_id.is_some(), chat_run.task_id), (true, None));
    assert_eq!(waiting(&run_of(&chat).await?).await?.0, RunStatus::Running);
    assert_eq!(
        waiting(&run_of(&other).await?).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );

    Ok(())
}

#[laravel::test]
async fn two_runs_of_one_task_on_overlapping_roots_wait_even_after_the_workdir_event(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, b) = (
        yard.world.agent("a", "/r").await?,
        yard.world.agent("b", "/r/sub").await?,
    );
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    let first = started(&mut daemon).await;
    send(&mut daemon, first.run_id, 1, workdir("/w/1/repo", false)).await;

    yard.mention(&app, &task, "@b entre").await;

    assert_eq!(
        waiting(&run_of(&b).await?).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );

    Ok(())
}

#[laravel::test]
async fn a_task_run_that_waits_for_its_agent_holds_the_next_run_of_its_task_and_not_of_another(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, b, c) = (
        yard.world.agent("a", "/r").await?,
        yard.world.agent("b", "/r/sub").await?,
        yard.world.agent("c", "/r/other").await?,
    );
    let (column_a, column_c) = (yard.column_of(&app, &a).await?, yard.column_of(&app, &c).await?);
    let mut daemon = yard.daemon("2.6").await;
    yard.task(&app, column_a, "X").await?;
    started(&mut daemon).await;
    let task_y = yard.task(&app, column_a, "Y").await?;
    yard.mention(&app, &task_y, "@b entre").await;
    yard.task(&app, column_c, "Z").await?;

    let z = started(&mut daemon).await;

    let y_runs: Vec<Run> = Run::query()
        .filter(Run::channel_id.eq(task_y.channel_id))
        .order_by(Run::id)
        .get()
        .await?;
    assert_eq!(
        waiting(&y_runs[0]).await?,
        (RunStatus::Queued, Some(WaitReason::AgentBusy))
    );
    assert_eq!(
        waiting(&run_of(&b).await?).await?,
        (RunStatus::Queued, Some(WaitReason::RootBusy))
    );
    assert_eq!(waiting(&run_of(&c).await?).await?.0, RunStatus::Running);
    assert_eq!(Run::find_or_fail(z.run_id).await?.agent_id, c.id);

    Ok(())
}

#[laravel::test]
async fn root_busy_puts_a_task_run_back_in_the_queue_as_held(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    yard.task(&app, column, "A").await?;
    let run = started(&mut daemon).await;

    daemon
        .send(DaemonMessage::RunRejected {
            run_id: run.run_id,
            reason: RejectReason::RootBusy,
            detail: None,
        })
        .await;
    let held = loop {
        let run = Run::find_or_fail(run.run_id).await?;
        if run.status == RunStatus::Queued {
            break run;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
    };

    assert_eq!((held.wait_reason, held.held), (Some(WaitReason::RootBusy), true));

    Ok(())
}

#[laravel::test]
async fn worktree_failed_ends_the_run_failed_with_the_detail_or_without_it(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, b) = (
        yard.world.agent("a", "/r/a").await?,
        yard.world.agent("b", "/r/b").await?,
    );
    let (first, second) = (yard.column_of(&app, &a).await?, yard.column_of(&app, &b).await?);
    let mut daemon = yard.daemon("2.6").await;
    yard.task(&app, first, "A").await?;
    yard.task(&app, second, "B").await?;
    let (one, two) = (started(&mut daemon).await, started(&mut daemon).await);

    for (run, detail) in [(&one, Some("fatal: a branch já existe")), (&two, None)] {
        daemon
            .send(DaemonMessage::RunRejected {
                run_id: run.run_id,
                reason: RejectReason::WorktreeFailed,
                detail: detail.map(str::to_owned),
            })
            .await;
    }
    loop {
        if support::world::run_count(RunStatus::Failed).await? == 2 {
            break;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert_eq!(
        Run::find_or_fail(one.run_id).await?.error.as_deref(),
        Some("não criei o worktree da Task no Device: fatal: a branch já existe")
    );
    assert_eq!(
        Run::find_or_fail(two.run_id).await?.error.as_deref(),
        Some("não criei o worktree da Task no Device")
    );

    Ok(())
}

#[laravel::test]
async fn the_workdir_event_records_the_folder_and_the_approval_shows_it(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    yard.task(&app, column, "A").await?;
    let run = started(&mut daemon).await;

    send(&mut daemon, run.run_id, 1, workdir("/w/1/repo", false)).await;
    send(
        &mut daemon,
        run.run_id,
        2,
        RunEvent::ApprovalRequested(ApprovalAsk {
            key: "k".to_owned(),
            part: Some(0),
            action: ApprovalAction::Command {
                command: "npm test".to_owned(),
            },
            reason: None,
            session_rules: vec![],
        }),
    )
    .await;

    let saved = Run::find_or_fail(run.run_id).await?;
    let approval = ApprovalRequest::query()
        .filter(ApprovalRequest::run_id.eq(run.run_id))
        .first_or_fail()
        .await?;
    assert_eq!(
        (saved.workdir.as_deref(), saved.root.as_deref()),
        (Some("/w/1/repo"), Some("/r"))
    );
    assert_eq!(approval.root, "/w/1/repo");

    Ok(())
}

#[laravel::test]
async fn a_stale_base_posts_one_notice_without_a_run(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    let run = started(&mut daemon).await;
    let before = Run::query().count().await?;

    send(&mut daemon, run.run_id, 1, workdir("/w/1/repo", true)).await;
    daemon
        .send(DaemonMessage::Event {
            run_id: run.run_id,
            sequence: 1,
            event: workdir("/w/1/repo", true),
        })
        .await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: run.run_id,
            sequence: 1
        })
    );

    let text = format!(
        "O Device {} não conseguiu atualizar o origin. A branch desta Task saiu da última versão conhecida da branch padrão.",
        yard.world.device.name
    );
    let notices: Vec<String> = notices_of(&task)
        .await?
        .into_iter()
        .filter(|body| *body == text)
        .collect();
    assert_eq!(notices.len(), 1);
    assert_eq!(Run::query().count().await?, before);

    Ok(())
}
