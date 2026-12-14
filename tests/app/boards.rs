use crate::support;

use app::actions::agent_instructions;
use app::actions::boards::{BoardError, ColumnInput, add_interactive_plan_to_every_board, remove_column, save_column};
use app::actions::device_channel::Presence;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::tasks::{TaskState, state_of};
use app::models::{Agent, Board, BoardColumn, Channel, ColumnKind, Message, Run, RunCause, RunStatus, Task, User};
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::run::{FinishResult, Part, RunEvent, Tokens};
use serde_json::{Value, json};
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

/// `general` with a `Board`: Backlog → Implementação (`dev`) → Revisão (`qa`) → Aprovação (a person) → Done.
pub(crate) struct Line {
    pub world: World,
    pub dev: Agent,
    pub qa: Agent,
    pub backlog: i64,
    pub build: i64,
    pub check: i64,
    pub approval: i64,
    pub done: i64,
}

pub(crate) struct Started {
    pub run_id: i64,
    pub input: String,
}

pub(crate) fn url(world: &World, rest: &str) -> String {
    format!("{}/{rest}", world.channel_url(&world.general))
}

pub(crate) async fn post(app: &Application, world: &World, rest: &str, body: Value) -> TestResponse {
    app.post(url(world, rest)).acting_as(&world.owner).json(body).await
}

pub(crate) async fn column(app: &Application, world: &World, body: Value) -> laravel::Result<i64> {
    let name = body["name"].as_str().expect("a name").to_owned();
    post(app, world, "columns", body).await.assert_redirect();

    Ok(BoardColumn::query()
        .filter(BoardColumn::name.eq(name))
        .first_or_fail()
        .await?
        .id)
}

pub(crate) async fn named(name: &str) -> laravel::Result<BoardColumn> {
    BoardColumn::query()
        .filter(BoardColumn::name.eq(name))
        .first_or_fail()
        .await
}

pub(crate) async fn line(app: &Application) -> laravel::Result<Line> {
    let world = world().await?;
    let dev = world.agent("dev", "/r/dev").await?;
    let qa = world.agent("qa", "/r/qa").await?;
    post(app, &world, "board", json!({})).await.assert_redirect();
    let done = named("Done").await?.id;
    let approval = column(
        app,
        &world,
        json!({ "name": "Aprovação", "kind": "review", "next_column_id": done }),
    )
    .await?;
    let check = column(
        app,
        &world,
        json!({ "name": "Revisão", "kind": "agent", "agent_id": qa.id, "instruction": "Confira o arquivo.", "next_column_id": approval, "position": 2 }),
    )
    .await?;
    let build = column(
        app,
        &world,
        json!({ "name": "Implementação", "kind": "agent", "agent_id": dev.id, "instruction": "Crie o arquivo.", "next_column_id": check, "position": 2 }),
    )
    .await?;
    let backlog = named("Backlog").await?.id;

    Ok(Line {
        world,
        dev,
        qa,
        backlog,
        build,
        check,
        approval,
        done,
    })
}

impl Line {
    pub(crate) async fn daemon(&self) -> FakeDaemon {
        let mut daemon = FakeDaemon::connect(&self.world.device, Presence::default());
        daemon.send(FakeDaemon::default_hello()).await;
        daemon.recv().await.expect("the server welcomes the daemon");

        daemon
    }

    pub(crate) async fn create(&self, app: &Application, column_id: i64, title: &str) -> laravel::Result<Task> {
        post(
            app,
            &self.world,
            "tasks",
            json!({ "column_id": column_id, "title": title, "description": "Escreva ola.txt" }),
        )
        .await
        .assert_redirect();

        Task::query().filter(Task::title.eq(title)).first_or_fail().await
    }

    pub(crate) async fn move_to(&self, app: &Application, task: &Task, column_id: i64) -> TestResponse {
        post(
            app,
            &self.world,
            &format!("tasks/{}/moves", task.id),
            json!({ "column_id": column_id }),
        )
        .await
    }

    pub(crate) async fn say(&self, app: &Application, task: &Task, body: &str) {
        app.post(format!(
            "/workspaces/{}/channels/{}/messages",
            self.world.workspace.id, task.channel_id
        ))
        .acting_as(&self.world.owner)
        .json(json!({ "body": body, "client_id": laravel::str::uuid() }))
        .await
        .assert_status(201);
    }
}

pub(crate) async fn start_of(daemon: &mut FakeDaemon) -> Started {
    loop {
        match daemon.recv().await {
            Some(ServerMessage::RunStart { run_id, input, .. }) => return Started { run_id, input },
            Some(ServerMessage::RunStop { .. }) | Some(ServerMessage::Ack { .. }) => {}
            other => panic!("expected run.start, got {other:?}"),
        }
    }
}

/// Calls a tool of the gateway as the CLI of the `Run` and returns the result.
pub(crate) async fn tool(daemon: &mut FakeDaemon, run_id: i64, method: &str, params: Value) -> Value {
    daemon
        .send(DaemonMessage::McpRequest {
            run_id,
            request_id: 1,
            method: method.to_owned(),
            params,
        })
        .await;
    loop {
        match daemon.recv().await {
            Some(ServerMessage::McpResponse { result, .. }) => return result,
            Some(_) => {}
            None => panic!("no answer to {method}"),
        }
    }
}

pub(crate) async fn call(daemon: &mut FakeDaemon, run_id: i64, name: &str, arguments: Value) -> (bool, String) {
    let result = tool(
        daemon,
        run_id,
        "tools/call",
        json!({ "name": name, "arguments": arguments }),
    )
    .await;
    let text = result["content"][0]["text"].as_str().unwrap_or_default().to_owned();

    (result["isError"] != json!(true), text)
}

pub(crate) async fn names(daemon: &mut FakeDaemon, run_id: i64) -> Vec<String> {
    tool(daemon, run_id, "tools/list", json!({})).await["tools"]
        .as_array()
        .expect("a tool list")
        .iter()
        .map(|tool| tool["name"].as_str().unwrap().to_owned())
        .collect()
}

/// Ends the `Run` and waits until the server saved it. Returns the `run.start` that followed, if one did.
pub(crate) async fn finish(daemon: &mut FakeDaemon, run_id: i64, result: FinishResult) -> Option<Started> {
    let events = [
        RunEvent::PartOpened {
            index: 0,
            part: Part::Text { text: String::new() },
        },
        RunEvent::PartClosed {
            index: 0,
            part: Part::Text {
                text: "Feito.".to_owned(),
            },
        },
        RunEvent::Finished {
            result,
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

    let (mut acked, mut next) = (false, None);
    while let Some(message) = daemon.recv().await {
        match message {
            ServerMessage::Ack { sequence: 3, .. } => acked = true,
            ServerMessage::RunStart { run_id, input, .. } => next = Some(Started { run_id, input }),
            _ => {}
        }
        if acked && next.is_some() {
            break;
        }
    }
    assert!(acked, "the server saved the end of the Run");

    next
}

pub(crate) async fn fresh(task: &Task) -> laravel::Result<Task> {
    Task::find_or_fail(task.id).await
}

pub(crate) async fn state(task: &Task) -> laravel::Result<TaskState> {
    let task = fresh(task).await?;
    let board = Board::find_or_fail(task.board_id).await?;

    state_of(
        &task,
        &BoardColumn::find_or_fail(task.column_id).await?,
        board.handoff_limit,
    )
    .await
}

pub(crate) async fn thread(task: &Task) -> laravel::Result<Vec<String>> {
    Ok(Message::query()
        .filter(Message::channel_id.eq(task.channel_id))
        .order_by(Message::sequence)
        .get()
        .await?
        .into_iter()
        .map(|message| message.body)
        .collect())
}

pub(crate) async fn runs_in(task: &Task) -> laravel::Result<Vec<Run>> {
    Run::query()
        .filter(Run::channel_id.eq(task.channel_id))
        .order_by(Run::id)
        .get()
        .await
}

#[laravel::test]
async fn a_task_goes_from_the_developer_to_the_reviewer_to_a_person(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Olá").await?;

    let build = start_of(&mut daemon).await;
    for part in [
        "working on task",
        "## Task",
        "Escreva ola.txt",
        "## Your stage: Implementação",
        "Crie o arquivo.",
        "complete_task",
    ] {
        assert!(build.input.contains(part), "missing {part:?} in {}", build.input);
    }
    assert!(
        names(&mut daemon, build.run_id)
            .await
            .contains(&"complete_task".to_owned())
    );
    let (ok, _) = call(
        &mut daemon,
        build.run_id,
        "complete_task",
        json!({ "summary": "Criei ola.txt." }),
    )
    .await;
    assert!(ok);
    assert_eq!(
        fresh(&task).await?.column_id,
        line.build,
        "the Task moves only when the Run ends"
    );

    let check = finish(&mut daemon, build.run_id, FinishResult::Completed)
        .await
        .expect("the reviewer starts");
    assert_eq!(fresh(&task).await?.column_id, line.check);
    assert_eq!(Run::find_or_fail(check.run_id).await?.agent_id, line.qa.id);
    assert!(check.input.contains("Confira o arquivo."), "{}", check.input);
    assert!(check.input.contains("Criei ola.txt."), "{}", check.input);
    call(&mut daemon, check.run_id, "complete_task", json!({})).await;
    assert!(
        finish(&mut daemon, check.run_id, FinishResult::Completed)
            .await
            .is_none()
    );

    assert_eq!(fresh(&task).await?.column_id, line.approval);
    assert_eq!(fresh(&task).await?.handoffs, 2);
    assert_eq!(state(&task).await?, TaskState::Review);

    post(
        &app,
        &line.world,
        &format!("tasks/{}/reviews", task.id),
        json!({ "decision": "approve" }),
    )
    .await
    .assert_redirect();
    assert_eq!(fresh(&task).await?.column_id, line.done);
    assert_eq!(fresh(&task).await?.handoffs, 0);
    assert_eq!(state(&task).await?, TaskState::Idle);
    let bodies = thread(&task).await?.join("\n");
    assert!(bodies.contains("Passou para **Revisão**"), "{bodies}");
    assert!(bodies.contains("Aprovou. Passou para **Done**"), "{bodies}");

    Ok(())
}

#[laravel::test]
async fn an_agent_rejects_to_where_the_task_came_from_and_a_reviewer_to_any_column_of_the_path(
    app: Application,
) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Volta").await?;
    let build = start_of(&mut daemon).await;
    let (ok, text) = call(&mut daemon, build.run_id, "reject_task", json!({ "reason": "nada" })).await;
    assert!(!ok, "a Task that came from nowhere cannot go back: {text}");
    call(&mut daemon, build.run_id, "complete_task", json!({})).await;
    let check = finish(&mut daemon, build.run_id, FinishResult::Completed)
        .await
        .expect("qa");
    let (ok, _) = call(&mut daemon, check.run_id, "reject_task", json!({})).await;
    assert!(!ok, "the reason is required");
    call(
        &mut daemon,
        check.run_id,
        "reject_task",
        json!({ "reason": "Falta o ponto final." }),
    )
    .await;
    let again = finish(&mut daemon, check.run_id, FinishResult::Completed)
        .await
        .expect("dev again");

    assert_eq!(fresh(&task).await?.column_id, line.build);
    assert!(again.input.contains("Falta o ponto final."), "{}", again.input);
    let (run, first) = (
        Run::find_or_fail(again.run_id).await?,
        Run::find_or_fail(build.run_id).await?,
    );
    assert_eq!(
        (run.agent_id, run.channel_id),
        (first.agent_id, first.channel_id),
        "one Session per Agent and Task"
    );

    line.move_to(&app, &task, line.approval).await.assert_redirect();
    let reviews = format!("tasks/{}/reviews", task.id);
    let review = |body: Value| post(&app, &line.world, &reviews, body);
    review(json!({ "decision": "reject", "column_id": line.done, "instruction": "x" }))
        .await
        .assert_invalid(&["instruction"]);
    review(json!({ "decision": "reject", "column_id": line.check, "instruction": " " }))
        .await
        .assert_invalid(&["instruction"]);
    review(json!({ "decision": "reject", "column_id": line.check, "instruction": "Revise de novo." }))
        .await
        .assert_redirect();
    assert_eq!(fresh(&task).await?.column_id, line.check);
    assert_eq!(state(&task).await?, TaskState::Running);

    Ok(())
}

#[laravel::test]
async fn a_person_who_moves_the_task_wins_over_the_agent(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Movida").await?;
    let build = start_of(&mut daemon).await;
    call(&mut daemon, build.run_id, "complete_task", json!({})).await;

    line.move_to(&app, &task, line.backlog).await.assert_redirect();

    let run = Run::find_or_fail(build.run_id).await?;
    assert_eq!((run.status, run.cause), (RunStatus::Stopped, Some(RunCause::TaskMoved)));
    let (ok, _) = call(&mut daemon, build.run_id, "complete_task", json!({})).await;
    assert!(!ok, "a stopped Run has no tools");
    assert!(
        finish(&mut daemon, build.run_id, FinishResult::Completed)
            .await
            .is_none()
    );
    assert_eq!(fresh(&task).await?.column_id, line.backlog);
    assert_eq!(fresh(&task).await?.entry, task.entry + 1, "each move is a new entry");
    assert_eq!(runs_in(&task).await?.len(), 1);
    line.move_to(&app, &task, line.backlog)
        .await
        .assert_invalid(&["column_id"]);

    Ok(())
}

#[laravel::test]
async fn the_handoff_limit_leaves_the_task_waiting_and_a_person_resets_it(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut board = Board::query().first_or_fail().await?;
    update!(board { handoff_limit: 1 }).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Limite").await?;
    let build = start_of(&mut daemon).await;
    call(&mut daemon, build.run_id, "complete_task", json!({})).await;
    let check = finish(&mut daemon, build.run_id, FinishResult::Completed)
        .await
        .expect("qa");
    call(&mut daemon, check.run_id, "complete_task", json!({})).await;
    assert!(
        finish(&mut daemon, check.run_id, FinishResult::Completed)
            .await
            .is_none()
    );

    assert_eq!(fresh(&task).await?.column_id, line.check);
    assert_eq!(state(&task).await?, TaskState::Limit);
    update!(board { handoff_limit: 5 }).await?;
    assert_eq!(
        state(&task).await?,
        TaskState::Held,
        "the Agent did conclude: the card does not say otherwise"
    );
    update!(board { handoff_limit: 1 }).await?;

    line.say(&app, &task, "Pode seguir.").await;
    assert_eq!(fresh(&task).await?.handoffs, 0);
    let again = start_of(&mut daemon).await;
    assert_eq!(
        Run::find_or_fail(again.run_id).await?.agent_id,
        line.qa.id,
        "no mention needed"
    );
    assert!(again.input.contains("Pode seguir."));
    call(&mut daemon, again.run_id, "complete_task", json!({})).await;
    finish(&mut daemon, again.run_id, FinishResult::Completed).await;
    assert_eq!(fresh(&task).await?.column_id, line.approval);

    Ok(())
}

#[laravel::test]
async fn without_a_signal_or_with_a_comment_waiting_the_task_stays(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Parada").await?;
    let build = start_of(&mut daemon).await;
    finish(&mut daemon, build.run_id, FinishResult::Completed).await;
    assert_eq!(
        (fresh(&task).await?.column_id, state(&task).await?),
        (line.build, TaskState::NoSignal)
    );

    line.say(&app, &task, "Faltou criar.").await;
    let second = start_of(&mut daemon).await;
    line.say(&app, &task, "Espere, use maiúsculas.").await;
    call(&mut daemon, second.run_id, "complete_task", json!({})).await;
    let third = finish(&mut daemon, second.run_id, FinishResult::Completed)
        .await
        .expect("the comment gets its own Run");
    assert_eq!(
        fresh(&task).await?.column_id,
        line.build,
        "the comment is read before the Task moves"
    );
    assert!(third.input.contains("maiúsculas"));

    call(&mut daemon, third.run_id, "complete_task", json!({})).await;
    finish(&mut daemon, third.run_id, FinishResult::Failed).await;
    assert_eq!(
        (fresh(&task).await?.column_id, state(&task).await?),
        (line.build, TaskState::Failed)
    );

    Ok(())
}

#[laravel::test]
async fn a_paused_task_stops_its_run_and_takes_no_trigger_until_resumed(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Pausa").await?;
    let build = start_of(&mut daemon).await;
    let pause = url(&line.world, &format!("tasks/{}/pause", task.id));

    app.post(&pause).acting_as(&line.world.owner).await.assert_redirect();
    let stopped = Run::find_or_fail(build.run_id).await?;
    assert_eq!(
        (stopped.status, stopped.cause),
        (RunStatus::Stopped, Some(RunCause::TaskPaused))
    );
    line.say(&app, &task, "@dev @qa alguém?").await;
    assert_eq!(runs_in(&task).await?.len(), 1);
    assert_eq!(state(&task).await?, TaskState::Paused);

    app.delete(&pause).acting_as(&line.world.owner).await.assert_redirect();
    assert_eq!(runs_in(&task).await?.len(), 2);
    app.delete(&pause).acting_as(&line.world.owner).await.assert_redirect();
    assert_eq!(runs_in(&task).await?.len(), 2, "a Run on the way is not asked twice");

    Ok(())
}

#[laravel::test]
async fn a_paused_agent_keeps_the_task_in_the_queue_as_blocked(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut dev = Agent::find_or_fail(line.dev.id).await?;
    update!(dev {
        paused_at: laravel::now()
    })
    .await?;

    let task = line.create(&app, line.build, "Bloqueada").await?;

    let runs = runs_in(&task).await?;
    assert_eq!(runs.len(), 1);
    assert_eq!(runs[0].status, RunStatus::Queued);
    assert_eq!(state(&task).await?, TaskState::Blocked);

    Ok(())
}

#[laravel::test]
async fn agents_read_the_board_and_create_only_where_no_run_starts(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    line.world
        .say(&app, &line.world.general, "@qa o que há no quadro?")
        .await
        .assert_status(201);
    let run = start_of(&mut daemon).await;
    let tools = names(&mut daemon, run.run_id).await;
    assert!(tools.contains(&"create_task".to_owned()));
    assert!(!tools.contains(&"complete_task".to_owned()), "no Task of its own");
    let (ok, _) = call(&mut daemon, run.run_id, "complete_task", json!({})).await;
    assert!(!ok);

    let (ok, text) = call(
        &mut daemon,
        run.run_id,
        "create_task",
        json!({ "title": "x", "column": "Implementação" }),
    )
    .await;
    assert!(!ok, "{text}");
    let (ok, _) = call(
        &mut daemon,
        run.run_id,
        "create_task",
        json!({ "title": "Depois", "description": "um dia" }),
    )
    .await;
    assert!(ok);
    let created = Task::query().filter(Task::title.eq("Depois")).first_or_fail().await?;
    assert_eq!(created.column_id, line.backlog);
    assert!(runs_in(&created).await?.is_empty());

    let (_, listed) = call(&mut daemon, run.run_id, "list_tasks", json!({})).await;
    assert!(listed.contains(&format!("- task {}: Depois", created.id)), "{listed}");
    let (_, read) = call(&mut daemon, run.run_id, "read_task", json!({ "task": created.id })).await;
    assert!(read.contains("column: Backlog") && read.contains("um dia"), "{read}");

    Ok(())
}

#[laravel::test]
async fn only_who_may_configure_changes_columns_and_only_participants_see_the_board(
    app: Application,
) -> laravel::Result<()> {
    let line = line(&app).await?;
    let (inside, outside) = line.world.other_members().await?;
    let task = line.create(&app, line.backlog, "Segredo").await?;
    let columns = url(&line.world, "columns");
    let body = json!({ "name": "Nova", "kind": "passive" });
    app.post(&columns)
        .acting_as(&inside)
        .json(body.clone())
        .await
        .assert_forbidden();
    app.post(&columns)
        .acting_as(&outside)
        .json(body)
        .await
        .assert_not_found();
    let moves = url(&line.world, &format!("tasks/{}/moves", task.id));
    app.post(&moves)
        .acting_as(&outside)
        .json(json!({ "column_id": line.done }))
        .await
        .assert_not_found();
    app.post(&moves)
        .acting_as(&inside)
        .json(json!({ "column_id": line.done }))
        .await
        .assert_redirect();

    // The Thread of a Task takes Messages only from who is in the Channel.
    app.post(format!(
        "/workspaces/{}/channels/{}/messages",
        line.world.workspace.id, task.channel_id
    ))
    .acting_as(&outside)
    .json(json!({ "body": "oi", "client_id": laravel::str::uuid() }))
    .await
    .assert_not_found();

    // Another Channel cannot reach the Task or the Column of this Board.
    let other = line.world.channel().await?;
    app.post(format!("{}/board", line.world.channel_url(&other)))
        .acting_as(&line.world.owner)
        .await
        .assert_redirect();
    app.post(format!("{}/tasks/{}/moves", line.world.channel_url(&other), task.id))
        .acting_as(&line.world.owner)
        .json(json!({ "column_id": line.done }))
        .await
        .assert_not_found();
    app.post(format!("{}/tasks", line.world.channel_url(&other)))
        .acting_as(&line.world.owner)
        .json(json!({ "column_id": line.done, "title": "x" }))
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_column_needs_an_invited_agent_and_a_column_with_tasks_stays(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let stranger = line.world.agent_outside("fora", "/r/fora").await?;
    post(
        &app,
        &line.world,
        "columns",
        json!({ "name": "X", "kind": "agent", "agent_id": stranger.id }),
    )
    .await
    .assert_invalid(&["agent_id"]);
    post(
        &app,
        &line.world,
        "columns",
        json!({ "name": "done", "kind": "passive" }),
    )
    .await
    .assert_invalid(&["name"]);
    line.create(&app, line.backlog, "Fica").await?;
    app.delete(url(&line.world, &format!("columns/{}", line.backlog)))
        .acting_as(&line.world.owner)
        .await
        .assert_invalid(&["name"]);
    app.delete(url(&line.world, &format!("columns/{}", line.done)))
        .acting_as(&line.world.owner)
        .await
        .assert_redirect();
    let approval = BoardColumn::find_or_fail(line.approval).await?;
    assert_eq!((approval.kind, approval.next_column_id), (ColumnKind::Review, None));

    let names: Vec<String> = BoardColumn::query()
        .order_by(BoardColumn::position)
        .get()
        .await?
        .into_iter()
        .map(|column| column.name)
        .collect();
    assert_eq!(
        names,
        ["InteractivePlan", "Backlog", "Implementação", "Revisão", "Aprovação"]
    );

    Ok(())
}

#[laravel::test]
async fn a_direct_message_has_no_board_and_the_channel_page_carries_it(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let task = line.create(&app, line.backlog, "Na página").await?;
    let direct: Channel = open_direct_message(&line.world.member, DirectTarget::Agent(line.dev.clone()))
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    app.post(format!("{}/board", line.world.channel_url(&direct)))
        .acting_as(&line.world.owner)
        .await
        .assert_not_found();

    let owner: &User = &line.world.owner;
    app.get(format!(
        "{}?task={}",
        line.world.channel_url(&line.world.general),
        task.id
    ))
    .acting_as(owner)
    .await
    .assert_ok()
    .assert_see("Na página")
    .assert_see("thread_id");

    Ok(())
}

#[laravel::test]
async fn a_task_that_waits_for_a_person_is_listed_only_to_who_sees_its_channel(
    app: Application,
) -> laravel::Result<()> {
    let line = line(&app).await?;
    line.create(&app, line.backlog, "Parada no Backlog").await?;
    let task = line.create(&app, line.approval, "Falta aprovar").await?;
    let general = line.world.channel_url(&line.world.general);

    app.get(&general)
        .acting_as(&line.world.owner)
        .await
        .assert_inertia()
        .has_count("shell.waiting_tasks", 1)
        .equals("shell.waiting_tasks.0.id", task.id)
        .equals("shell.waiting_tasks.0.state", "review");
    app.post(url(&line.world, &format!("tasks/{}/pause", task.id)))
        .acting_as(&line.world.owner)
        .await
        .assert_redirect();
    app.get(&general)
        .acting_as(&line.world.owner)
        .await
        .assert_inertia()
        .has_count("shell.waiting_tasks", 0);

    Ok(())
}

#[laravel::test]
async fn a_new_column_can_take_the_tasks_of_the_one_before_it(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let publish = column(
        &app,
        &line.world,
        json!({ "name": "Publicar", "kind": "review", "next_column_id": line.done, "position": 5, "after_column_id": line.approval }),
    )
    .await?;

    assert_eq!(named("Aprovação").await?.next_column_id, Some(publish));
    column(
        &app,
        &line.world,
        json!({ "name": "Ideias", "kind": "passive", "after_column_id": line.backlog }),
    )
    .await?;
    assert_eq!(
        named("Backlog").await?.next_column_id,
        None,
        "a passive Column has no destination"
    );

    Ok(())
}

#[laravel::test]
async fn the_ready_line_is_chained_and_only_for_a_board_without_one(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let dev = world.agent("dev", "/r/dev").await?;
    post(&app, &world, "board", json!({})).await.assert_redirect();
    let body = json!({ "implementer_id": dev.id, "reviewer_id": dev.id });

    post(
        &app,
        &world,
        "board/line",
        json!({ "implementer_id": dev.id, "reviewer_id": dev.id + 99 }),
    )
    .await
    .assert_invalid(&["agent_id"]);
    assert_eq!(BoardColumn::query().count().await?, 3, "a refusal writes nothing");
    post(&app, &world, "board/line", body.clone()).await.assert_redirect();

    let columns = BoardColumn::query().order_by(BoardColumn::position).get().await?;
    let names: Vec<&str> = columns.iter().map(|column| column.name.as_str()).collect();
    assert_eq!(
        names,
        [
            "InteractivePlan",
            "Backlog",
            "Implementação",
            "Revisão",
            "Aprovação",
            "Done"
        ]
    );
    for pair in columns[2..].windows(2) {
        assert_eq!(pair[0].next_column_id, Some(pair[1].id));
    }
    post(&app, &world, "board/line", body).await.assert_invalid(&["line"]);

    Ok(())
}

#[laravel::test]
async fn an_agent_called_into_the_thread_of_another_column_cannot_move_the_task(
    app: Application,
) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Visita").await?;
    start_of(&mut daemon).await;
    line.say(&app, &task, "@qa dá uma olhada").await;
    let visit = start_of(&mut daemon).await;
    assert_eq!(Run::find_or_fail(visit.run_id).await?.agent_id, line.qa.id);

    assert!(
        !names(&mut daemon, visit.run_id)
            .await
            .contains(&"complete_task".to_owned())
    );
    let (ok, _) = call(&mut daemon, visit.run_id, "complete_task", json!({})).await;
    assert!(!ok, "only the Agent of the Column signals");
    assert_eq!(Run::find_or_fail(visit.run_id).await?.signal, None);

    Ok(())
}

#[laravel::test]
async fn a_task_rejected_into_the_last_column_does_not_look_finished(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.done, "Reaberta").await?;
    line.move_to(&app, &task, line.check).await.assert_redirect();
    let check = start_of(&mut daemon).await;
    call(
        &mut daemon,
        check.run_id,
        "reject_task",
        json!({ "reason": "falta o arquivo" }),
    )
    .await;
    finish(&mut daemon, check.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&task).await?.column_id, line.done, "back to where it came from");
    assert_eq!(state(&task).await?, TaskState::Rejected);
    app.get(line.world.channel_url(&line.world.general))
        .acting_as(&line.world.owner)
        .await
        .assert_inertia()
        .equals("shell.waiting_tasks.0.state", "rejected");
    line.say(&app, &task, "Visto.").await;
    assert_eq!(state(&task).await?, TaskState::Idle);

    Ok(())
}

#[laravel::test]
async fn changing_who_answers_for_a_column_stops_the_run_in_it(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    line.create(&app, line.build, "Troca").await?;
    let build = start_of(&mut daemon).await;

    app.put(url(&line.world, &format!("columns/{}", line.build)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "Implementação", "kind": "agent", "agent_id": line.qa.id, "next_column_id": line.check }))
        .await
        .assert_redirect();

    let run = Run::find_or_fail(build.run_id).await?;
    assert_eq!(
        (run.status, run.cause),
        (RunStatus::Stopped, Some(RunCause::ColumnChanged))
    );

    Ok(())
}

#[laravel::test]
async fn a_task_rejected_to_a_person_does_not_look_ready_to_approve(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.approval, "Volta").await?;
    assert_eq!(state(&task).await?, TaskState::Review);
    line.move_to(&app, &task, line.check).await.assert_redirect();
    let check = start_of(&mut daemon).await;
    call(
        &mut daemon,
        check.run_id,
        "reject_task",
        json!({ "reason": "ainda não" }),
    )
    .await;
    finish(&mut daemon, check.run_id, FinishResult::Completed).await;

    assert_eq!(fresh(&task).await?.column_id, line.approval);
    assert_eq!(state(&task).await?, TaskState::Rejected);

    Ok(())
}

#[laravel::test]
async fn the_instructions_of_the_agent_come_before_the_task_and_the_stage(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    agent_instructions::write(&line.world.owner, &line.dev, "Responda em francês.", 0)
        .await?
        .expect("the write is valid");
    let mut daemon = line.daemon().await;
    let task = line.create(&app, line.build, "Olá").await?;

    let input = start_of(&mut daemon).await.input;

    let opening = format!(
        "You are @dev, working on task {} of the board of #geral.\n\
         Your final text is posted in the thread of the task as your reply.\n\n\
         ## Your instructions (revision 1)\n\n",
        task.id
    );
    assert!(input.starts_with(&opening), "input: {input}");
    let after = format!(
        "before you answer.\n\n## Task {}: Olá\n\nEscreva ola.txt\n\n## Your stage: Implementação\n\nCrie o arquivo.",
        task.id
    );
    assert!(input.contains(&after), "input: {input}");
    let (_, rest) = input.split_once("Crie o arquivo.").expect("the stage");
    assert!(rest.contains("## Other agents here\n\n"), "input: {input}");

    Ok(())
}

pub(crate) async fn plan_column() -> laravel::Result<BoardColumn> {
    BoardColumn::query()
        .filter(BoardColumn::kind.eq(ColumnKind::InteractivePlan))
        .first_or_fail()
        .await
}

fn input(column: &BoardColumn) -> ColumnInput {
    ColumnInput {
        name: column.name.clone(),
        kind: column.kind,
        agent_id: column.agent_id,
        instruction: column.instruction.clone(),
        next_column_id: column.next_column_id,
        position: None,
        after_column_id: None,
    }
}

async fn save(world: &World, current: Option<&BoardColumn>, input: ColumnInput) -> Result<(), BoardError> {
    let board = Board::query().first_or_fail().await.map_err(BoardError::from)?;

    save_column(&world.general, &board, current, input).await
}

#[laravel::test]
async fn a_new_board_starts_with_the_interactive_plan_before_backlog_and_done(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    post(&app, &world, "board", json!({})).await.assert_redirect();

    let columns = BoardColumn::query().order_by(BoardColumn::position).get().await?;
    let shape: Vec<(&str, ColumnKind, i32)> = columns
        .iter()
        .map(|column| (column.name.as_str(), column.kind, column.position))
        .collect();
    assert_eq!(
        shape,
        [
            ("InteractivePlan", ColumnKind::InteractivePlan, 0),
            ("Backlog", ColumnKind::Passive, 1),
            ("Done", ColumnKind::Passive, 2),
        ]
    );
    assert_eq!(columns[0].next_column_id, Some(columns[1].id));
    assert_eq!(columns[0].agent_id, None);

    Ok(())
}

#[laravel::test]
async fn the_interactive_plan_is_fixed_but_its_agent_instruction_and_destination_change(
    app: Application,
) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let fixed = |result: Result<(), BoardError>| matches!(result, Err(BoardError::FixedColumn));

    assert!(fixed(remove_column(&line.world.general, &plan).await));
    assert!(fixed(
        save(
            &line.world,
            Some(&plan),
            ColumnInput {
                name: "Entrevista".into(),
                ..input(&plan)
            }
        )
        .await
    ));
    assert!(fixed(
        save(
            &line.world,
            Some(&plan),
            ColumnInput {
                position: Some(2),
                ..input(&plan)
            }
        )
        .await
    ));
    assert!(fixed(
        save(
            &line.world,
            Some(&plan),
            ColumnInput {
                kind: ColumnKind::Agent,
                agent_id: Some(line.dev.id),
                ..input(&plan)
            }
        )
        .await
    ));
    app.delete(url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .await
        .assert_invalid(&["name"]);

    app.put(url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "InteractivePlan", "kind": "interactive_plan", "agent_id": line.qa.id, "instruction": "Entreviste.", "next_column_id": line.build }))
        .await
        .assert_redirect();
    let plan = plan_column().await?;
    assert_eq!(
        (
            plan.agent_id,
            plan.instruction.as_deref(),
            plan.next_column_id,
            plan.position
        ),
        (Some(line.qa.id), Some("Entreviste."), Some(line.build), 0)
    );
    assert!(
        save(
            &line.world,
            Some(&plan),
            ColumnInput {
                agent_id: None,
                ..input(&plan)
            }
        )
        .await
        .is_ok()
    );
    assert_eq!(
        plan_column().await?.agent_id,
        None,
        "without an Agent the Column is valid"
    );

    Ok(())
}

#[laravel::test]
async fn no_other_column_takes_the_place_or_the_kind_of_the_interactive_plan(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let new = |name: &str, kind: ColumnKind| ColumnInput {
        name: name.to_owned(),
        kind,
        agent_id: None,
        instruction: None,
        next_column_id: None,
        position: None,
        after_column_id: None,
    };

    assert!(matches!(
        save(&line.world, None, new("Outra entrevista", ColumnKind::InteractivePlan)).await,
        Err(BoardError::FixedColumn)
    ));
    assert!(matches!(
        save(
            &line.world,
            None,
            ColumnInput {
                position: Some(0),
                ..new("Primeira", ColumnKind::Passive)
            }
        )
        .await,
        Err(BoardError::FixedColumn)
    ));
    let backlog = BoardColumn::find_or_fail(line.backlog).await?;
    assert!(matches!(
        save(
            &line.world,
            Some(&backlog),
            ColumnInput {
                position: Some(0),
                ..input(&backlog)
            }
        )
        .await,
        Err(BoardError::FixedColumn)
    ));
    assert!(matches!(
        save(
            &line.world,
            None,
            ColumnInput {
                next_column_id: Some(plan.id),
                ..new("Volta", ColumnKind::Review)
            }
        )
        .await,
        Err(BoardError::BadDestination)
    ));
    assert_eq!(BoardColumn::query().count().await?, 6, "a refusal writes nothing");

    Ok(())
}

#[laravel::test]
async fn the_interactive_plan_does_not_count_for_the_column_limit(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    post(&app, &world, "board", json!({})).await.assert_redirect();
    for index in 0..18 {
        save(
            &world,
            None,
            ColumnInput {
                name: format!("Coluna {index}"),
                kind: ColumnKind::Passive,
                agent_id: None,
                instruction: None,
                next_column_id: None,
                position: None,
                after_column_id: None,
            },
        )
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    }
    assert_eq!(
        BoardColumn::query().count().await?,
        21,
        "20 Columns and the InteractivePlan"
    );

    let refused = save(
        &world,
        None,
        ColumnInput {
            name: "A 21ª".to_owned(),
            kind: ColumnKind::Passive,
            agent_id: None,
            instruction: None,
            next_column_id: None,
            position: None,
            after_column_id: None,
        },
    )
    .await;
    assert!(matches!(refused, Err(BoardError::TooManyColumns)));

    Ok(())
}

#[laravel::test]
async fn the_interactive_plan_is_never_the_last_column(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    post(&app, &world, "board", json!({})).await.assert_redirect();
    let done = named("Done").await?;
    assert!(remove_column(&world.general, &done).await.is_ok());

    let backlog = named("Backlog").await?;
    assert!(matches!(
        remove_column(&world.general, &backlog).await,
        Err(BoardError::LastColumn)
    ));

    Ok(())
}

#[laravel::test]
async fn a_task_moved_to_the_interactive_plan_starts_the_run_of_its_agent(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = line.create(&app, line.backlog, "Entrevista").await?;

    line.move_to(&app, &task, plan.id).await.assert_redirect();
    assert!(runs_in(&task).await?.is_empty(), "no Agent, no Run");
    assert_eq!(state(&task).await?, TaskState::NotStarted);

    line.move_to(&app, &task, line.backlog).await.assert_redirect();
    app.put(url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "InteractivePlan", "kind": "interactive_plan", "agent_id": line.qa.id, "instruction": "Entreviste o Member.", "next_column_id": line.backlog }))
        .await
        .assert_redirect();
    let mut daemon = line.daemon().await;
    line.move_to(&app, &task, plan.id).await.assert_redirect();

    let started = start_of(&mut daemon).await;
    assert_eq!(Run::find_or_fail(started.run_id).await?.agent_id, line.qa.id);
    assert!(
        started.input.contains("## Your stage: InteractivePlan"),
        "{}",
        started.input
    );
    assert!(started.input.contains("Entreviste o Member."), "{}", started.input);
    assert!(
        names(&mut daemon, started.run_id)
            .await
            .contains(&"complete_task".to_owned())
    );

    Ok(())
}

#[laravel::test]
async fn one_more_round_starts_the_agent_of_the_interactive_plan(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let plan = plan_column().await?;
    let task = line.create(&app, plan.id, "Sem Agent ainda").await?;
    assert_eq!(state(&task).await?, TaskState::NotStarted);

    app.put(url(&line.world, &format!("columns/{}", plan.id)))
        .acting_as(&line.world.owner)
        .json(json!({ "name": "InteractivePlan", "kind": "interactive_plan", "agent_id": line.qa.id, "next_column_id": line.backlog }))
        .await
        .assert_redirect();
    assert!(
        runs_in(&task).await?.is_empty(),
        "choosing the Agent starts nothing by itself"
    );

    let mut daemon = line.daemon().await;
    let pause = url(&line.world, &format!("tasks/{}/pause", task.id));
    app.delete(&pause).acting_as(&line.world.owner).await.assert_redirect();
    let first = start_of(&mut daemon).await;
    finish(&mut daemon, first.run_id, FinishResult::Failed).await;
    assert_eq!(state(&task).await?, TaskState::Failed);

    app.delete(&pause).acting_as(&line.world.owner).await.assert_redirect();
    assert_eq!(runs_in(&task).await?.len(), 2);

    Ok(())
}

#[laravel::test]
async fn an_agent_does_not_create_a_task_in_the_interactive_plan(app: Application) -> laravel::Result<()> {
    let line = line(&app).await?;
    let mut daemon = line.daemon().await;
    line.world
        .say(&app, &line.world.general, "@qa crie uma Task")
        .await
        .assert_status(201);
    let run = start_of(&mut daemon).await;

    let (ok, text) = call(
        &mut daemon,
        run.run_id,
        "create_task",
        json!({ "title": "x", "column": "InteractivePlan" }),
    )
    .await;
    assert!(!ok, "{text}");
    assert_eq!(Task::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_migration_puts_the_interactive_plan_first_in_every_board(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let board = create!(Board {
        channel_id: world.general.id
    })
    .await?;
    let mut ids = Vec::new();
    for (position, name) in [
        (0, "Backlog"),
        (1, "InteractivePlan"),
        (2, "Done"),
        (3, "InteractivePlan (antiga)"),
    ] {
        let column = create!(BoardColumn {
            board_id: board.id,
            name: name,
            kind: ColumnKind::Passive,
            position: position,
        })
        .await?;
        ids.push(column.id);
    }

    add_interactive_plan_to_every_board().await?;
    add_interactive_plan_to_every_board().await?;

    let columns = BoardColumn::query().order_by(BoardColumn::position).get().await?;
    let shape: Vec<(&str, ColumnKind, i32)> = columns
        .iter()
        .map(|column| (column.name.as_str(), column.kind, column.position))
        .collect();
    assert_eq!(
        shape,
        [
            ("InteractivePlan", ColumnKind::InteractivePlan, 0),
            ("Backlog", ColumnKind::Passive, 1),
            ("InteractivePlan (antiga 2)", ColumnKind::Passive, 2),
            ("Done", ColumnKind::Passive, 3),
            ("InteractivePlan (antiga)", ColumnKind::Passive, 4),
        ]
    );
    assert_eq!(columns[0].next_column_id, Some(ids[0]));

    Ok(())
}
