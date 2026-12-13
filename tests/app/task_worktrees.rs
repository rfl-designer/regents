use crate::support;

use app::actions::agent_memory;
use app::actions::device_channel::Presence;
use app::actions::wiki::{self, Draft, Writer};
use app::models::{
    Agent, AgentSession, ApprovalRequest, BoardColumn, ColumnKind, Device, Message, Run, RunStatus, Task,
    TaskWorktreeRemoval, WaitReason,
};
use laravel::model::update;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, KeptReason, KeptWorktree, RejectReason, ServerMessage};
use regents_protocol::run::{ApprovalAction, ApprovalAsk, FinishResult, RunEvent, Tokens};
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
                "next_column_id": self.done, "position": 2,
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
async fn one_agent_runs_two_tasks_of_one_channel_together(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let (task_x, task_y) = (yard.task(&app, column, "X").await?, yard.task(&app, column, "Y").await?);

    let (one, two) = (started(&mut daemon).await, started(&mut daemon).await);

    assert_eq!((one.task_id, two.task_id), (Some(task_x.id), Some(task_y.id)));
    let runs = support::world::runs_of(&a).await?;
    assert_eq!(runs.len(), 2);
    assert!(runs.iter().all(|run| run.status == RunStatus::Running));

    Ok(())
}

#[laravel::test]
async fn a_run_waiting_for_its_root_does_not_hold_the_other_runs_of_its_agent(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let (a, b) = (yard.world.agent("a", "/r").await?, yard.world.agent("b", "/r").await?);
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    yard.world
        .say(&app, &yard.world.general, "@b oi")
        .await
        .assert_status(201);
    started(&mut daemon).await;
    yard.world
        .say(&app, &yard.world.general, "@a oi")
        .await
        .assert_status(201);
    let chat = run_of(&a).await?;
    assert_eq!(waiting(&chat).await?, (RunStatus::Queued, Some(WaitReason::RootBusy)));

    let task = yard.task(&app, column, "X").await?;

    assert_eq!(started(&mut daemon).await.task_id, Some(task.id));
    assert_eq!(waiting(&chat).await?, (RunStatus::Queued, Some(WaitReason::RootBusy)));
    assert_eq!(waiting(&run_of(&b).await?).await?.0, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn two_tasks_of_one_agent_run_together_and_the_run_of_a_sub_root_waits_in_its_task(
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
    started(&mut daemon).await;
    yard.mention(&app, &task_y, "@b entre").await;
    yard.task(&app, column_c, "Z").await?;

    let z = started(&mut daemon).await;

    let y_runs: Vec<Run> = Run::query()
        .filter(Run::channel_id.eq(task_y.channel_id))
        .order_by(Run::id)
        .get()
        .await?;
    assert_eq!(waiting(&y_runs[0]).await?.0, RunStatus::Running);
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

impl Yard {
    async fn move_to(&self, app: &Application, task: &Task, column_id: i64) {
        app.post(format!(
            "{}/tasks/{}/moves",
            self.world.channel_url(&self.world.general),
            task.id
        ))
        .acting_as(&self.world.owner)
        .json(json!({ "column_id": column_id }))
        .await
        .assert_redirect();
    }

    /// A `Task` that no `Run` ever touched, in the last `Column`.
    async fn task_in_done(&self, app: &Application, title: &str) -> laravel::Result<Task> {
        self.task(app, self.done, title).await
    }

    /// A `Run` of `agent` in the `Thread` of `task`, written down as one of `device`.
    async fn run_on(&self, agent: &Agent, task: &Task, device: &Device) -> laravel::Result<Run> {
        let (channel_id, device_id) = (task.channel_id, device.id);
        Run::factory()
            .for_(Run::agent, agent)
            .state(move |run, _| {
                run.channel_id(channel_id)
                    .device_id(device_id)
                    .status(RunStatus::Completed)
            })
            .create()
            .await
    }

    async fn other_device(&self, name: &str) -> laravel::Result<Device> {
        let name = name.to_owned();
        Device::factory()
            .for_(Device::user, &self.world.owner)
            .state(move |device, _| device.name(name.clone()))
            .create()
            .await
    }
}

fn kept(repository: &str, reason: KeptReason) -> KeptWorktree {
    KeptWorktree {
        repository: repository.to_owned(),
        reason,
    }
}

/// The next `worktree.remove` of the daemon: `(task_id, generation)`.
async fn removal_request(daemon: &mut FakeDaemon) -> Option<(i64, i32)> {
    while let Some(message) = daemon.recv().await {
        if let ServerMessage::WorktreeRemove { task_id, generation } = message {
            return Some((task_id, generation));
        }
    }

    None
}

async fn pending(task: &Task, device: &Device) -> laravel::Result<Option<i32>> {
    Ok(TaskWorktreeRemoval::query()
        .filter(TaskWorktreeRemoval::task_id.eq(task.id) & TaskWorktreeRemoval::device_id.eq(device.id))
        .first()
        .await?
        .map(|removal| removal.generation))
}

/// Waits until `pending` shows `expected`: the server sends the request before the commit and answers run apart.
async fn pending_becomes(task: &Task, device: &Device, expected: Option<i32>) -> laravel::Result<Option<i32>> {
    let mut seen = pending(task, device).await?;
    for _ in 0..100 {
        if seen == expected {
            break;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
        seen = pending(task, device).await?;
    }

    Ok(seen)
}

async fn answer(daemon: &mut FakeDaemon, task: &Task, generation: i32, kept: Vec<KeptWorktree>) {
    daemon
        .send(DaemonMessage::WorktreeRemoval {
            task_id: task.id,
            generation,
            kept,
        })
        .await;
}

async fn finish_run(daemon: &mut FakeDaemon, run_id: i64, sequence: i64) {
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence,
            event: RunEvent::Finished {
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
        })
        .await;
}

fn kept_text(device: &Device, lines: &[&str]) -> String {
    let head = match lines.len() {
        1 => "O worktree desta Task ficou",
        _ => "Os worktrees desta Task ficaram",
    };
    format!("{head} no Device {}: {}", device.name, lines.join(" · "))
}

#[laravel::test]
async fn entering_the_last_column_asks_each_device_of_the_runs_and_the_offline_one_on_connect(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    let offline = yard.other_device("notebook").await?;
    yard.run_on(&a, &task, &offline).await?;
    let channel_id = task.channel_id;
    let no_device = Run::factory()
        .for_(Run::agent, &a)
        .state(move |run, _| run.channel_id(channel_id))
        .create()
        .await?;

    yard.move_to(&app, &task, yard.done).await;

    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 1)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    assert_eq!(pending(&task, &offline).await?, Some(1));
    assert_eq!(
        TaskWorktreeRemoval::query().count().await?,
        2,
        "the Run without a Device asks nothing (run {})",
        no_device.id
    );
    let mut late = FakeDaemon::connect(&offline, Presence::default());
    late.send(FakeDaemon::hello_with_protocol("2.6")).await;
    late.recv().await.expect("the server welcomes the daemon");
    assert_eq!(removal_request(&mut late).await, Some((task.id, 1)));

    Ok(())
}

#[laravel::test]
async fn a_request_of_a_task_that_left_the_last_column_is_not_sent_when_the_device_connects(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    let offline = yard.other_device("notebook").await?;
    yard.run_on(&a, &task, &offline).await?;
    yard.move_to(&app, &task, yard.done).await;
    yard.move_to(&app, &task, column).await;
    assert_eq!(pending(&task, &offline).await?, Some(1));

    let mut late = FakeDaemon::connect(&offline, Presence::default());
    late.send(FakeDaemon::hello_with_protocol("2.6")).await;
    late.recv().await.expect("the server welcomes the daemon");

    assert_eq!(removal_request(&mut late).await, None);

    Ok(())
}

#[laravel::test]
async fn a_board_with_one_column_never_asks_for_the_removal(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    yard.world.agent("a", "/r").await?;
    let mut daemon = yard.daemon("2.6").await;
    let board = BoardColumn::find_or_fail(yard.done).await?.board_id;
    for column in BoardColumn::query()
        .filter(
            BoardColumn::board_id.eq(board)
                & BoardColumn::id.ne(yard.done)
                & BoardColumn::kind.ne(ColumnKind::InteractivePlan),
        )
        .get()
        .await?
    {
        app.delete(format!(
            "{}/columns/{}",
            yard.world.channel_url(&yard.world.general),
            column.id
        ))
        .acting_as(&yard.world.owner)
        .await
        .assert_redirect();
    }
    let task = yard.task_in_done(&app, "A").await?;

    yard.mention(&app, &task, "@a entre").await;
    let run = started(&mut daemon).await;
    finish_run(&mut daemon, run.run_id, 1).await;

    assert_eq!(removal_request(&mut daemon).await, None);
    assert_eq!(TaskWorktreeRemoval::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn a_2_5_device_gets_no_request_and_keeps_the_pending_row(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.5").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;

    yard.move_to(&app, &task, yard.done).await;

    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    assert_eq!(removal_request(&mut daemon).await, None);

    Ok(())
}

#[laravel::test]
async fn entering_the_last_column_twice_leaves_one_request_with_the_generation_added(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 1)));

    yard.move_to(&app, &task, column).await;
    yard.move_to(&app, &task, yard.done).await;

    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 2)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(2)).await?, Some(2));
    assert_eq!(TaskWorktreeRemoval::query().count().await?, 1);

    Ok(())
}

#[laravel::test]
async fn a_run_that_ends_with_the_task_in_the_last_column_asks_again_with_the_generation_added(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task_in_done(&app, "A").await?;
    assert_eq!(
        TaskWorktreeRemoval::query().count().await?,
        0,
        "creating the Task asks nothing"
    );

    yard.mention(&app, &task, "@a entre").await;
    let first = started(&mut daemon).await;
    finish_run(&mut daemon, first.run_id, 1).await;

    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 1)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));

    yard.mention(&app, &task, "@a de novo").await;
    let second = started(&mut daemon).await;
    finish_run(&mut daemon, second.run_id, 1).await;

    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 2)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(2)).await?, Some(2));
    assert_eq!(support::world::runs_of(&a).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn a_run_that_ends_outside_the_last_column_asks_nothing(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    yard.task(&app, column, "A").await?;
    let run = started(&mut daemon).await;

    finish_run(&mut daemon, run.run_id, 1).await;
    assert_eq!(
        daemon.recv().await,
        Some(ServerMessage::Ack {
            run_id: run.run_id,
            sequence: 1
        })
    );

    assert_eq!(TaskWorktreeRemoval::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn an_answer_with_dirty_and_unpushed_items_posts_one_notice_and_ends_the_request(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 1)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    let (runs, messages) = (Run::query().count().await?, notices_of(&task).await?.len());

    answer(
        &mut daemon,
        &task,
        1,
        vec![kept("app", KeptReason::Dirty), kept("lib", KeptReason::Unpushed)],
    )
    .await;

    assert_eq!(pending_becomes(&task, &yard.world.device, None).await?, None);
    let notices = notices_of(&task).await?;
    assert_eq!(notices.len(), messages + 1);
    assert_eq!(
        notices.last().map(String::as_str),
        Some(
            kept_text(
                &yard.world.device,
                &[
                    "app: há mudanças fora de commit.",
                    "lib: há commits que não estão no origin."
                ]
            )
            .as_str()
        )
    );
    let posted = Message::query()
        .filter(Message::channel_id.eq(task.channel_id))
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await?;
    assert_eq!((posted.member_id, posted.agent_id), (None, None));
    assert_eq!(Run::query().count().await?, runs);

    Ok(())
}

#[laravel::test]
async fn an_empty_answer_ends_the_request_and_posts_nothing(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 1)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    let messages = notices_of(&task).await?.len();

    answer(&mut daemon, &task, 1, vec![]).await;

    assert_eq!(pending_becomes(&task, &yard.world.device, None).await?, None);
    assert_eq!(notices_of(&task).await?.len(), messages);

    Ok(())
}

#[laravel::test]
async fn a_busy_item_posts_nothing_and_keeps_the_request_but_its_dirty_siblings_are_told(
    app: Application,
) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(removal_request(&mut daemon).await, Some((task.id, 1)));
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    let messages = notices_of(&task).await?.len();

    answer(&mut daemon, &task, 1, vec![kept("app", KeptReason::Busy)]).await;
    answer(
        &mut daemon,
        &task,
        1,
        vec![kept("app", KeptReason::Busy), kept("lib", KeptReason::Dirty)],
    )
    .await;
    // The answers come in order: once this notice is there, the first answer is done.
    for _ in 0..100 {
        if notices_of(&task).await?.len() > messages {
            break;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert_eq!(
        notices_of(&task).await?.split_off(messages),
        vec![kept_text(&yard.world.device, &["lib: há mudanças fora de commit."])]
    );
    assert_eq!(pending(&task, &yard.world.device).await?, Some(1));

    Ok(())
}

#[laravel::test]
async fn a_reason_the_server_does_not_know_keeps_the_request(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    let messages = notices_of(&task).await?.len();

    answer(
        &mut daemon,
        &task,
        1,
        vec![kept("app", KeptReason::Unknown), kept("lib", KeptReason::Dirty)],
    )
    .await;
    for _ in 0..100 {
        if notices_of(&task).await?.len() > messages {
            break;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert_eq!(
        notices_of(&task).await?.split_off(messages),
        vec![kept_text(&yard.world.device, &["lib: há mudanças fora de commit."])]
    );
    assert_eq!(pending(&task, &yard.world.device).await?, Some(1));

    Ok(())
}

#[laravel::test]
async fn a_late_answer_of_an_old_generation_keeps_the_request(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    yard.move_to(&app, &task, column).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(2)).await?, Some(2));
    let messages = notices_of(&task).await?.len();

    answer(&mut daemon, &task, 1, vec![kept("app", KeptReason::Dirty)]).await;
    for _ in 0..100 {
        if notices_of(&task).await?.len() > messages {
            break;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert_eq!(
        notices_of(&task).await?.split_off(messages),
        vec![kept_text(&yard.world.device, &["app: há mudanças fora de commit."])]
    );
    assert_eq!(pending(&task, &yard.world.device).await?, Some(2));

    Ok(())
}

#[laravel::test]
async fn an_unchecked_item_tells_the_thread_once_and_ends_the_request(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    yard.move_to(&app, &task, yard.done).await;
    assert_eq!(pending_becomes(&task, &yard.world.device, Some(1)).await?, Some(1));
    let messages = notices_of(&task).await?.len();

    answer(&mut daemon, &task, 1, vec![kept("app", KeptReason::Unchecked)]).await;
    for _ in 0..100 {
        if notices_of(&task).await?.len() > messages {
            break;
        }
        laravel::task::sleep(std::time::Duration::from_millis(20)).await;
    }

    assert_eq!(
        notices_of(&task).await?.split_off(messages),
        vec![kept_text(&yard.world.device, &["app: não consegui checar o worktree."])]
    );
    assert_eq!(pending(&task, &yard.world.device).await?, None);

    Ok(())
}

#[laravel::test]
async fn an_answer_for_a_task_without_a_request_of_that_device_is_ignored(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let mine = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;
    let other = yard.task(&app, column, "B").await?;
    let notebook = yard.other_device("notebook").await?;
    let mut run = Run::query()
        .filter(Run::channel_id.eq(other.channel_id))
        .first_or_fail()
        .await?;
    update!(run {
        device_id: Some(notebook.id),
        status: RunStatus::Completed
    })
    .await?;
    yard.move_to(&app, &mine, yard.done).await;
    yard.move_to(&app, &other, yard.done).await;
    assert_eq!(pending_becomes(&mine, &yard.world.device, Some(1)).await?, Some(1));
    assert_eq!(pending_becomes(&other, &notebook, Some(1)).await?, Some(1));
    let (mine_before, other_before) = (notices_of(&mine).await?.len(), notices_of(&other).await?.len());

    answer(&mut daemon, &other, 1, vec![kept("app", KeptReason::Dirty)]).await;
    answer(&mut daemon, &mine, 1, vec![]).await;
    assert_eq!(pending_becomes(&mine, &yard.world.device, None).await?, None);

    assert_eq!(pending(&other, &notebook).await?, Some(1));
    assert_eq!(notices_of(&other).await?.len(), other_before);
    assert_eq!(notices_of(&mine).await?.len(), mine_before);

    Ok(())
}

#[laravel::test]
async fn reordering_columns_asks_nothing(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let column = yard.column_of(&app, &a).await?;
    let mut daemon = yard.daemon("2.6").await;
    let task = yard.task(&app, column, "A").await?;
    started(&mut daemon).await;

    app.put(format!(
        "{}/columns/{}",
        yard.world.channel_url(&yard.world.general),
        yard.done
    ))
    .acting_as(&yard.world.owner)
    .json(json!({ "name": "Done", "kind": "passive", "position": 1 }))
    .await
    .assert_redirect();

    let last = BoardColumn::query()
        .order_by(BoardColumn::position.desc())
        .first_or_fail()
        .await?;
    assert_eq!(last.id, column, "the Task column is now the last one");
    assert_eq!(Task::find_or_fail(task.id).await?.column_id, column);
    assert_eq!(TaskWorktreeRemoval::query().count().await?, 0);
    assert_eq!(removal_request(&mut daemon).await, None);

    Ok(())
}

struct Chat {
    run_id: i64,
    native_session_id: Option<String>,
    session_root: Option<String>,
    input: String,
}

async fn chat_start(daemon: &mut FakeDaemon) -> Chat {
    match daemon.recv().await {
        Some(ServerMessage::RunStart {
            run_id,
            native_session_id,
            session_root,
            input,
            ..
        }) => Chat {
            run_id,
            native_session_id,
            session_root,
            input,
        },
        other => panic!("expected run.start, got {other:?}"),
    }
}

async fn session_of(agent: &Agent, yard: &Yard) -> laravel::Result<AgentSession> {
    AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(yard.world.general.id))
        .first_or_fail()
        .await
}

fn session_started(id: &str) -> RunEvent {
    RunEvent::Started {
        native_session_id: id.to_owned(),
    }
}

fn completed() -> RunEvent {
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
    }
}

/// Sends the `events` from `sequence` on and waits for the `ack` of the last one: the server saves a batch of events
/// together, so it may hold the `ack` of an earlier one.
async fn send_all(daemon: &mut FakeDaemon, run_id: i64, sequence: i64, events: Vec<RunEvent>) {
    let last = sequence + events.len() as i64 - 1;
    for (sequence, event) in (sequence..).zip(events) {
        daemon
            .send(DaemonMessage::Event {
                run_id,
                sequence,
                event,
            })
            .await;
    }
    while daemon.recv().await != Some(ServerMessage::Ack { run_id, sequence: last }) {}
}

/// One chat `Run` that starts the native session `id` in `folder` (or in the root of the `Agent`) and ends.
async fn chat_run(app: &Application, yard: &Yard, daemon: &mut FakeDaemon, id: &str, folder: Option<&str>) -> Chat {
    yard.world
        .say(app, &yard.world.general, "@a oi")
        .await
        .assert_status(201);
    let start = chat_start(daemon).await;
    let mut events: Vec<RunEvent> = folder.map(|folder| workdir(folder, false)).into_iter().collect();
    events.extend([session_started(id), completed()]);
    send_all(daemon, start.run_id, 1, events).await;

    start
}

#[laravel::test]
async fn the_started_event_records_the_native_root(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let mut daemon = yard.daemon("2.6").await;

    chat_run(&app, &yard, &mut daemon, "s1", Some("/w/1/repo")).await;
    assert_eq!(session_of(&a, &yard).await?.native_root.as_deref(), Some("/w/1/repo"));

    yard.world
        .say(&app, &yard.world.general, "@a de novo")
        .await
        .assert_status(201);
    let again = chat_start(&mut daemon).await;
    let mut session = session_of(&a, &yard).await?;
    update!(session {
        version: session.version + 1
    })
    .await?;
    send_all(
        &mut daemon,
        again.run_id,
        1,
        vec![workdir("/w/2/repo", false), session_started("s2"), completed()],
    )
    .await;

    let after = session_of(&a, &yard).await?;
    assert_eq!(
        (after.native_session_id.as_deref(), after.native_root.as_deref()),
        (Some("s1"), Some("/w/1/repo")),
        "a started of an old version of the Session changes nothing"
    );

    Ok(())
}

#[laravel::test]
async fn the_run_that_resumes_carries_the_session_root_of_a_2_6_device(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let mut daemon = yard.daemon("2.6").await;
    let first = chat_run(&app, &yard, &mut daemon, "s1", Some("/w/1/repo")).await;
    assert_eq!((first.native_session_id, first.session_root), (None, None));

    yard.world
        .say(&app, &yard.world.general, "@a dois")
        .await
        .assert_status(201);
    let second = chat_start(&mut daemon).await;
    assert_eq!(
        (second.native_session_id.as_deref(), second.session_root.as_deref()),
        (Some("s1"), Some("/w/1/repo"))
    );
    send_all(&mut daemon, second.run_id, 1, vec![completed()]).await;

    let mut session = session_of(&a, &yard).await?;
    update!(session {
        native_root: None::<String>
    })
    .await?;
    yard.world
        .say(&app, &yard.world.general, "@a tres")
        .await
        .assert_status(201);
    let third = chat_start(&mut daemon).await;
    assert_eq!(
        (third.native_session_id.as_deref(), third.session_root.as_deref()),
        (Some("s1"), Some("/r")),
        "a Session from before the delivery has no native root: the root of the Agent stands in"
    );

    Ok(())
}

#[laravel::test]
async fn a_2_5_device_gets_no_session_root(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    yard.world.agent("a", "/r").await?;
    let mut daemon = yard.daemon("2.5").await;
    chat_run(&app, &yard, &mut daemon, "s1", None).await;

    yard.world
        .say(&app, &yard.world.general, "@a dois")
        .await
        .assert_status(201);
    let second = chat_start(&mut daemon).await;

    assert_eq!(
        (second.native_session_id.as_deref(), second.session_root),
        (Some("s1"), None)
    );

    Ok(())
}

#[laravel::test]
async fn a_session_lost_by_folder_reseeds_and_the_run_goes_on(app: Application) -> laravel::Result<()> {
    let yard = yard(&app).await?;
    let a = yard.world.agent("a", "/r").await?;
    let page = Draft {
        title: "Reembolso",
        summary: "Prazo de 14 dias",
        content: "texto",
    };
    wiki::write(
        yard.world.workspace.id,
        None,
        &page,
        None,
        Writer::Member(yard.world.member.id),
    )
    .await?
    .unwrap();
    agent_memory::write(a.id, "Prefiro respostas curtas.", 0, Writer::Agent(a.id))
        .await?
        .unwrap();
    let mut daemon = yard.daemon("2.6").await;
    let first = chat_run(&app, &yard, &mut daemon, "s1", Some("/w/1/repo")).await;
    assert!(
        first.input.contains("Prefiro respostas curtas."),
        "input: {}",
        first.input
    );

    yard.world
        .say(&app, &yard.world.general, "@a dois")
        .await
        .assert_status(201);
    let second = chat_start(&mut daemon).await;
    assert!(
        !second.input.contains("Prefiro respostas curtas."),
        "input: {}",
        second.input
    );
    daemon
        .send(DaemonMessage::RunRejected {
            run_id: second.run_id,
            reason: RejectReason::SessionLost,
            detail: None,
        })
        .await;

    let retry = chat_start(&mut daemon).await;
    assert_eq!(retry.run_id, second.run_id);
    assert_eq!((retry.native_session_id, retry.session_root), (None, None));
    assert!(
        retry.input.contains("Prefiro respostas curtas."),
        "input: {}",
        retry.input
    );
    assert!(retry.input.contains("Reembolso"), "input: {}", retry.input);
    send_all(
        &mut daemon,
        retry.run_id,
        1,
        vec![workdir("/w/2/repo", false), session_started("s2"), completed()],
    )
    .await;

    let session = session_of(&a, &yard).await?;
    assert_eq!(
        (session.native_session_id.as_deref(), session.native_root.as_deref()),
        (Some("s2"), Some("/w/2/repo"))
    );

    Ok(())
}
