use crate::support;

use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::run_input;
use app::models::{
    Agent, AgentSession, BoardColumn, BudgetWindow, Channel, ChannelVisibility, ConversationKind, Member, Message,
    RoutineFiring, Run, RunStatus, RunTrigger, Task, User, Workspace,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::{Value, json};
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

const ENDED: &str = "Só dá para reexecutar um Run que falhou, foi interrompido ou foi parado.";
const TASK_LEFT: &str = "A Task saiu da Column deste Run; ele não roda de novo.";
const PAUSED: &str = "@nora está pausado.";
const OPEN: &str = "@nora já tem um Run em aberto nesta conversa.";
const NOT_PRESENT: &str = "@nora não participa mais desta conversa.";
const TRIGGER_DELETED: &str = "A Message que pediu este Run foi apagada.";
const ROUTINE_OPEN: &str = "A Routine já tem um Run em aberto.";
const NOT_PARTICIPANT: &str = "Só quem participa da conversa pode reexecutar.";
/// The `retry_block` of `run` in the conversation page and in its panel, which must say the same.
async fn block_of(app: &Application, world: &World, channel: &Channel, run: &Run) -> laravel::Result<Value> {
    let page = app.get(world.channel_url(channel)).acting_as(&world.owner).await;
    let messages = page.assert_inertia().page().props["conversation"]["messages"].clone();
    let message = messages
        .as_array()
        .and_then(|all| all.iter().find(|message| message["run"]["id"] == run.id))
        .or_abort(500)?;
    let block = message["run"]["retry_block"].clone();
    app.get(format!("{}/runs/{}", world.channel_url(channel), run.id))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("run.retry_block", block.clone());

    Ok(block)
}

const TRIGGER: &str = "Crie o arquivo ola.txt.";

/// A `Run` of `agent` in `channel` that ended `status`, triggered by `trigger`. It started in the `Session` of version 0
/// when `started` is set.
async fn ended(
    agent: &Agent,
    channel: &Channel,
    trigger: &Message,
    status: RunStatus,
    started: bool,
    sequence: i64,
) -> laravel::Result<Run> {
    let reply = create!(Message {
        channel_id: channel.id,
        agent_id: agent.id,
        sequence: sequence,
        body: "Não consegui.",
    })
    .await?;
    let run = Run::factory()
        .for_(Run::agent, agent)
        .for_(Run::channel, channel)
        .for_(Run::message, &reply)
        .state(move |run, _| {
            run.status(status)
                .agent_name("nora".to_owned())
                .device_name("mac-da-ana".to_owned())
                .error(Some("token vencido".to_owned()))
                .started_at(started.then(laravel::now))
                .session_version(started.then_some(0))
        })
        .create()
        .await?;
    create!(RunTrigger {
        run_id: run.id,
        message_id: trigger.id,
    })
    .await?;

    Ok(run)
}

/// A `Message` of the `Member` in `channel` that asks `nora` for the file.
async fn trigger_of(world: &World, channel: &Channel, sequence: i64) -> laravel::Result<Message> {
    create!(Message {
        channel_id: channel.id,
        member_id: Some(world.member.id),
        sequence: sequence,
        body: TRIGGER,
    })
    .await
}

fn retry_url(world: &World, channel: &Channel, run: &Run) -> String {
    format!(
        "/workspaces/{}/channels/{}/runs/{}/retries",
        world.workspace.id, channel.id, run.id
    )
}

async fn retry(app: &Application, world: &World, channel: &Channel, run: &Run) -> TestResponse {
    app.post(retry_url(world, channel, run))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
}

async fn runs_in(channel: &Channel) -> laravel::Result<u64> {
    Run::query().filter(Run::channel_id.eq(channel.id)).count().await
}

async fn replies_of(agent: &Agent, channel: &Channel) -> laravel::Result<Vec<Message>> {
    Message::query()
        .filter(Message::channel_id.eq(channel.id) & Message::agent_id.eq(agent.id))
        .order_by(Message::sequence)
        .get()
        .await
}

/// The `Message`s of `channel` that no person and no `Agent` wrote: the notices of the system.
async fn notices(channel: &Channel) -> laravel::Result<Vec<Message>> {
    Message::query()
        .filter(
            Message::channel_id.eq(channel.id)
                & Message::member_id.is_null()
                & Message::agent_id.is_null()
                & Message::notice.is_not_null(),
        )
        .get()
        .await
}

/// The `Run` that the retry created: the newest of `agent`.
async fn newest(agent: &Agent) -> laravel::Result<Run> {
    runs_of(agent).await?.pop().or_abort(500)
}

async fn trigger_ids(run: &Run) -> laravel::Result<Vec<i64>> {
    let mut ids: Vec<i64> = RunTrigger::query()
        .filter(RunTrigger::run_id.eq(run.id))
        .get()
        .await?
        .into_iter()
        .map(|trigger| trigger.message_id)
        .collect();
    ids.sort_unstable();

    Ok(ids)
}

async fn set_budget(agent: &Agent, tokens: i64, input: i64) -> laravel::Result<()> {
    let mut current = Agent::find_or_fail(agent.id).await?;
    update!(current {
        budget_tokens: Some(tokens),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;
    Run::factory()
        .for_(Run::agent, agent)
        .state(move |run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(input)
                .triggered_at(laravel::now().minus(1.seconds()))
        })
        .create()
        .await?;

    Ok(())
}

#[laravel::test]
async fn a_failed_run_is_retried_as_a_new_run_with_the_same_triggers(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    let old_before = Run::find_or_fail(old.id).await?;
    let old_reply = replies_of(&agent, &world.general).await?;

    assert_eq!(block_of(&app, &world, &world.general, &old).await?, Value::Null);

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(201)
        .assert_json_path("run.retry_of_id", old.id)
        .assert_json_path("run.retry_of_message_id", old.message_id);

    let runs = runs_of(&agent).await?;
    assert_eq!(runs.len(), 2, "one new Run");
    let new = newest(&agent).await?;
    assert_eq!(new.status, RunStatus::Queued);
    assert_eq!(new.channel_id, world.general.id);
    assert_eq!(trigger_ids(&new).await?, [trigger.id], "the same trigger");
    assert_eq!(
        replies_of(&agent, &world.general).await?.len(),
        old_reply.len() + 1,
        "one new Message"
    );

    let old_after = Run::find_or_fail(old.id).await?;
    assert_eq!(old_after.status, old_before.status);
    assert_eq!(old_after.error, old_before.error);
    assert_eq!(
        old_after.updated_at, old_before.updated_at,
        "the old Run does not change"
    );
    assert_eq!(trigger_ids(&old_after).await?, [trigger.id]);
    let old_reply_after = Message::find_or_fail(old_reply[0].id).await?;
    assert_eq!(
        old_reply_after.body, old_reply[0].body,
        "the old Message keeps its body"
    );
    assert_eq!(old_reply_after.sequence, old_reply[0].sequence);

    Ok(())
}

#[laravel::test]
async fn a_retry_keeps_every_trigger_of_the_old_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let first = trigger_of(&world, &world.general, 100).await?;
    let second = trigger_of(&world, &world.general, 101).await?;
    let old = ended(&agent, &world.general, &first, RunStatus::Failed, true, 102).await?;
    create!(RunTrigger {
        run_id: old.id,
        message_id: second.id,
    })
    .await?;

    retry(&app, &world, &world.general, &old).await.assert_status(201);

    assert_eq!(trigger_ids(&newest(&agent).await?).await?, [first.id, second.id]);

    Ok(())
}

#[laravel::test]
async fn a_retry_starts_at_once_on_a_connected_device(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    retry(&app, &world, &world.general, &old).await.assert_status(201);

    assert_eq!(newest(&agent).await?.status, RunStatus::Running);

    Ok(())
}

#[laravel::test]
async fn an_agent_that_left_the_conversation_is_not_retried(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent_outside("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", NOT_PRESENT);
    assert_eq!(block_of(&app, &world, &world.general, &old).await?, "not_present");

    assert_eq!(runs_of(&agent).await?.len(), 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn an_archived_agent_is_not_retried_and_a_paused_one_has_no_block(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;

    update!(agent {
        paused_at: laravel::now()
    })
    .await?;
    assert_eq!(
        block_of(&app, &world, &world.general, &old).await?,
        Value::Null,
        "a pause passes"
    );

    update!(agent {
        archived_at: laravel::now()
    })
    .await?;
    assert_eq!(block_of(&app, &world, &world.general, &old).await?, "archived");
    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", "Este Agent está arquivado.");

    Ok(())
}

#[laravel::test]
async fn a_completed_run_is_not_retried(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let done = ended(&agent, &world.general, &trigger, RunStatus::Completed, true, 101).await?;

    retry(&app, &world, &world.general, &done)
        .await
        .assert_status(409)
        .assert_json_path("error", ENDED);

    assert_eq!(runs_of(&agent).await?.len(), 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn a_running_run_is_not_retried(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let running = ended(&agent, &world.general, &trigger, RunStatus::Running, true, 101).await?;

    retry(&app, &world, &world.general, &running)
        .await
        .assert_status(409)
        .assert_json_path("error", ENDED);

    assert_eq!(runs_of(&agent).await?.len(), 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn an_interrupted_or_a_stopped_run_is_retried(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let lost = ended(&agent, &world.general, &trigger, RunStatus::Interrupted, true, 101).await?;
    let stopped = ended(&agent, &world.general, &trigger, RunStatus::Stopped, false, 102).await?;

    retry(&app, &world, &world.general, &lost).await.assert_status(201);
    let mut waiting = Run::query()
        .filter(Run::agent_id.eq(agent.id) & Run::status.eq(RunStatus::Queued))
        .first_or_fail()
        .await?;
    update!(waiting {
        status: RunStatus::Completed,
    })
    .await?;
    retry(&app, &world, &world.general, &stopped).await.assert_status(201);

    assert_eq!(runs_of(&agent).await?.len(), 4, "one new Run for each");

    Ok(())
}

#[laravel::test]
async fn a_member_who_does_not_join_the_conversation_cannot_retry(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let public = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Public))
        .create()
        .await?;
    let trigger = trigger_of(&world, &public, 100).await?;
    let old = ended(&agent, &public, &trigger, RunStatus::Failed, true, 101).await?;
    let visitor = member_in(&world.workspace, "Bia").await?;

    app.post(retry_url(&world, &public, &old))
        .acting_as(&visitor)
        .json(json!({}))
        .await
        .assert_status(403)
        .assert_json_path("error", NOT_PARTICIPANT);

    assert_eq!(runs_in(&public).await?, 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn a_user_who_cannot_read_the_conversation_gets_404(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let private = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    let trigger = trigger_of(&world, &private, 100).await?;
    let old = ended(&agent, &private, &trigger, RunStatus::Failed, true, 101).await?;
    let outsider = member_in(&world.workspace, "Bia").await?;
    db::transaction(async |tx| join_channel(tx, &world.member, &private).await).await?;
    world.enroll(&private, &agent).await?;

    app.post(retry_url(&world, &private, &old))
        .acting_as(&outsider)
        .json(json!({}))
        .await
        .assert_not_found();
    retry(&app, &world, &private, &old).await.assert_status(201);

    assert_eq!(runs_in(&private).await?, 2, "only the participant's retry adds a Run");

    Ok(())
}

#[laravel::test]
async fn a_firing_is_retried_in_the_same_thread_without_a_new_firing(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma o dia.").await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 100,
        body: "",
    })
    .await?;
    let firing = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &reply)
        .state(move |run, _| {
            run.status(RunStatus::Failed)
                .routine_id(Some(routine.id))
                .error(Some("token vencido".to_owned()))
                .started_at(Some(laravel::now()))
                .session_version(Some(0))
        })
        .create()
        .await?;
    let instruction = trigger_of(&world, &world.general, 101).await?;
    create!(RunTrigger {
        run_id: firing.id,
        message_id: instruction.id,
    })
    .await?;
    create!(RoutineFiring {
        routine_id: routine.id,
        run_id: Some(firing.id),
        scheduled_at: laravel::now(),
    })
    .await?;
    let firings = RoutineFiring::query().count().await?;

    retry(&app, &world, &world.general, &firing).await.assert_status(201);

    let new = newest(&agent).await?;
    assert_eq!(new.channel_id, firing.channel_id, "the same Thread");
    assert_eq!(new.routine_id, Some(routine.id), "still a Firing's Run");
    assert_eq!(RoutineFiring::query().count().await?, firings, "no new Firing");

    Ok(())
}

#[laravel::test]
async fn a_firing_retry_waits_while_its_routine_has_another_open_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma o dia.").await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 100,
        body: "",
    })
    .await?;
    let firing = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &reply)
        .state(move |run, _| run.status(RunStatus::Failed).routine_id(Some(routine.id)))
        .create()
        .await?;
    let instruction = trigger_of(&world, &world.general, 101).await?;
    create!(RunTrigger {
        run_id: firing.id,
        message_id: instruction.id,
    })
    .await?;
    let next = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 102,
        body: "",
    })
    .await?;
    Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &next)
        .state(move |run, _| run.status(RunStatus::Queued).routine_id(Some(routine.id)))
        .create()
        .await?;

    retry(&app, &world, &world.general, &firing)
        .await
        .assert_status(409)
        .assert_json_path("error", ROUTINE_OPEN);

    Ok(())
}

#[laravel::test]
async fn a_firing_that_never_started_is_retried_with_the_routine_header(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let routine = world.routine(&agent, "Resuma o dia.").await?;
    let parent = trigger_of(&world, &world.general, 100).await?;
    let thread = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(move |channel, _| {
            channel
                .kind(ConversationKind::Thread)
                .root_channel_id(Some(world.general.id))
                .parent_message_id(Some(parent.id))
        })
        .create()
        .await?;
    let reply = create!(Message {
        channel_id: thread.id,
        agent_id: agent.id,
        sequence: 101,
        body: "",
    })
    .await?;
    let firing = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &thread)
        .for_(Run::message, &reply)
        .state(move |run, _| run.status(RunStatus::Stopped).routine_id(Some(routine.id)))
        .create()
        .await?;
    create!(RunTrigger {
        run_id: firing.id,
        message_id: parent.id,
    })
    .await?;
    create!(RoutineFiring {
        routine_id: routine.id,
        run_id: Some(firing.id),
        scheduled_at: laravel::now(),
    })
    .await?;

    retry(&app, &world, &thread, &firing).await.assert_status(201);

    let new = newest(&agent).await?;
    let session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(thread.id))
        .first_or_fail()
        .await?;
    let input = run_input::build(&new, &session).await?;
    assert!(
        input.text.contains("running the routine \"Resumo da manhã\""),
        "the routine header: {}",
        input.text
    );

    Ok(())
}

#[laravel::test]
async fn a_task_run_is_retried_while_the_task_stays_in_its_column(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let dev = world.agent("dev", "/r/dev").await?;
    let task = task_in_dev_column(&app, &world, &dev).await?;
    let old = failed_task_run(&task).await?;

    retry(&app, &world, &task_channel(&task).await?, &old)
        .await
        .assert_status(201);

    let new = newest(&dev).await?;
    assert_eq!(new.task_entry, Some(task.entry), "the same entry of the Task");

    Ok(())
}

#[laravel::test]
async fn a_task_run_is_refused_when_the_task_left_its_column(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let dev = world.agent("dev", "/r/dev").await?;
    let task = task_in_dev_column(&app, &world, &dev).await?;
    let old = failed_task_run(&task).await?;
    let channel = task_channel(&task).await?;
    let backlog = BoardColumn::query()
        .filter(BoardColumn::name.eq("Backlog"))
        .first_or_fail()
        .await?;
    app.post(format!(
        "/workspaces/{}/channels/{}/tasks/{}/moves",
        world.workspace.id, world.general.id, task.id
    ))
    .acting_as(&world.owner)
    .json(json!({ "column_id": backlog.id }))
    .await
    .assert_redirect();

    retry(&app, &world, &channel, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", TASK_LEFT);
    app.get(format!("{}/runs/{}", world.channel_url(&channel), old.id))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("run.retry_block", "task_left");

    assert_eq!(runs_in(&channel).await?, 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn a_budget_exhausted_discards_the_retry_with_a_notice(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    set_budget(&agent, 1_000, 1_200).await?;

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("budget_exhausted", true);

    assert_eq!(runs_in(&world.general).await?, 1, "no new Run");
    let notice = notices(&world.general).await?;
    assert_eq!(notice.len(), 1, "one notice of the system");
    assert!(
        notice[0].body.contains("esgotado"),
        "the notice says the Budget ran out"
    );

    Ok(())
}

#[laravel::test]
async fn a_paused_agent_refuses_the_retry_with_its_reason(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    let mut paused = Agent::find_or_fail(agent.id).await?;
    update!(paused {
        paused_at: Some(laravel::now()),
    })
    .await?;

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", PAUSED);

    assert_eq!(runs_of(&agent).await?.len(), 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn a_second_retry_while_the_first_one_waits_creates_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;

    retry(&app, &world, &world.general, &old).await.assert_status(201);
    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", OPEN);

    assert_eq!(runs_of(&agent).await?.len(), 2, "one new Run, not two");

    Ok(())
}

#[laravel::test]
async fn a_second_retry_while_the_first_one_runs_creates_no_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    retry(&app, &world, &world.general, &old).await.assert_status(201);
    let mut first = newest(&agent).await?;
    update!(first {
        status: RunStatus::Running,
        started_at: laravel::now(),
    })
    .await?;

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", OPEN);

    assert_eq!(runs_of(&agent).await?.len(), 2, "one new Run, not two");

    update!(first {
        status: RunStatus::Failed,
        finished_at: laravel::now(),
    })
    .await?;
    retry(&app, &world, &world.general, &old).await.assert_status(201);

    Ok(())
}

#[laravel::test]
async fn a_run_whose_trigger_was_deleted_is_not_retried(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let mut trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Stopped, false, 101).await?;
    update!(trigger {
        body: "",
        deleted_at: laravel::now(),
    })
    .await?;

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", TRIGGER_DELETED);
    assert_eq!(block_of(&app, &world, &world.general, &old).await?, "trigger_deleted");

    assert_eq!(runs_of(&agent).await?.len(), 1, "no new Run");

    Ok(())
}

#[laravel::test]
async fn a_retry_of_a_run_that_started_here_says_why_it_ended_and_sends_the_trigger_again(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    retry(&app, &world, &world.general, &old).await.assert_status(201);
    let new = newest(&agent).await?;
    let mut session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(world.general.id))
        .first_or_fail()
        .await?;
    update!(session {
        native_session_id: Some("sessao-nativa".to_owned()),
    })
    .await?;

    let input = run_input::build(&new, &session).await?;

    assert!(
        input
            .text
            .contains("Your previous run ended Failed (token vencido). Try again: answer the request below"),
        "the framing: {}",
        input.text
    );
    assert!(
        input.text.ends_with(TRIGGER),
        "the trigger closes the input: {}",
        input.text
    );

    Ok(())
}

#[laravel::test]
async fn a_retry_of_an_older_run_asks_for_its_own_trigger_and_keeps_the_newer_messages_read(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Failed, true, 101).await?;
    let mut newer = trigger_of(&world, &world.general, 102).await?;
    update!(newer {
        body: "Conte os arquivos."
    })
    .await?;
    ended(&agent, &world.general, &newer, RunStatus::Completed, true, 103).await?;
    retry(&app, &world, &world.general, &old).await.assert_status(201);
    let new = newest(&agent).await?;
    let mut session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(world.general.id))
        .first_or_fail()
        .await?;
    update!(session {
        native_session_id: Some("sessao-nativa".to_owned()),
        last_sequence: 102,
    })
    .await?;

    let input = run_input::build(&new, &session).await?;

    assert!(input.text.ends_with(TRIGGER), "the retried request: {}", input.text);
    assert!(
        !input.text.contains("Conte os arquivos."),
        "the newer request was already read: {}",
        input.text
    );
    assert_eq!(
        input.sequence, 102,
        "the next Run does not read the newer Message again"
    );

    Ok(())
}

#[laravel::test]
async fn a_retry_of_a_run_that_never_started_sends_the_trigger_again(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&agent, &world.general, &trigger, RunStatus::Stopped, false, 101).await?;
    retry(&app, &world, &world.general, &old).await.assert_status(201);
    let new = newest(&agent).await?;
    let session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id) & AgentSession::channel_id.eq(world.general.id))
        .first_or_fail()
        .await?;

    let input = run_input::build(&new, &session).await?;

    assert!(input.text.contains(TRIGGER), "the trigger goes again: {}", input.text);
    assert!(!input.text.contains("Try again"), "no framing: {}", input.text);

    Ok(())
}

/// `general` with a `Board`: the column `Implementação` of `dev`, an `Agent` column, and a `Task` in it.
async fn task_in_dev_column(app: &Application, world: &World, dev: &Agent) -> laravel::Result<Task> {
    let url = world.channel_url(&world.general);
    app.post(format!("{url}/board"))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    let backlog = BoardColumn::query()
        .filter(BoardColumn::name.eq("Backlog"))
        .first_or_fail()
        .await?;
    app.post(format!("{url}/columns"))
        .acting_as(&world.owner)
        .json(json!({ "name": "Implementação", "kind": "agent", "agent_id": dev.id, "instruction": "Crie o arquivo.", "next_column_id": backlog.id, "position": 1 }))
        .await
        .assert_redirect();
    let column = BoardColumn::query()
        .filter(BoardColumn::name.eq("Implementação"))
        .first_or_fail()
        .await?;
    app.post(format!("{url}/tasks"))
        .acting_as(&world.owner)
        .json(json!({ "column_id": column.id, "title": "Escrever", "description": "Escreva ola.txt" }))
        .await
        .assert_redirect();

    Task::query().filter(Task::title.eq("Escrever")).first_or_fail().await
}

async fn task_channel(task: &Task) -> laravel::Result<Channel> {
    Channel::find_or_fail(task.channel_id).await
}

/// The `Run` that the `Task` queued, marked `Failed` as if the `Agent` had ended it.
async fn failed_task_run(task: &Task) -> laravel::Result<Run> {
    let mut run = Run::query()
        .filter(Run::channel_id.eq(task.channel_id))
        .first_or_fail()
        .await?;
    update!(run {
        status: RunStatus::Failed,
        started_at: Some(laravel::now()),
        error: Some("token vencido".to_owned()),
    })
    .await?;

    Ok(run)
}

async fn member_in(workspace: &Workspace, name: &'static str) -> laravel::Result<User> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .create()
        .await?;

    Ok(user)
}

#[laravel::test]
async fn a_run_of_the_maestro_without_a_device_is_not_retried(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    let trigger = trigger_of(&world, &world.general, 100).await?;
    let old = ended(&maestro, &world.general, &trigger, RunStatus::Failed, true, 101).await?;

    retry(&app, &world, &world.general, &old)
        .await
        .assert_status(409)
        .assert_json_path("error", "Um Owner ou Admin precisa ligar o maestro a um Device.");
    assert_eq!(runs_of(&maestro).await?.len(), 1, "no new Run");

    Ok(())
}
