use crate::support;

use app::actions::channels::join_channel;
use app::actions::device_channel::Presence;
use app::actions::workspaces::create_workspace;
use app::models::{
    Agent, Channel, ChannelVisibility, Member, Message, Notice, Run, RunPayload, RunStatus, RunTrigger, User, Workspace,
};
use laravel::db::{self, Json};
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use support::fake_daemon::FakeDaemon;
use support::world::{World, runs_of, world};

const STDERR: &str = "apiKeyHelper falhou: token fim-do-stderr-marca vencido";

/// A `Run` of `agent` in `channel` that failed, with its reply `Message`, the stderr of the CLI, its model and its four
/// token counts.
async fn failed(agent: &Agent, channel: &Channel, sequence: i64) -> laravel::Result<Run> {
    let reply = create!(Message {
        channel_id: channel.id,
        agent_id: agent.id,
        sequence: sequence,
        body: "",
    })
    .await?;

    Run::factory()
        .for_(Run::agent, agent)
        .for_(Run::channel, channel)
        .for_(Run::message, &reply)
        .state(|run, _| {
            run.status(RunStatus::Failed)
                .agent_name("nora".to_owned())
                .device_name("mac-da-ana".to_owned())
                .model(Some("claude-haiku-5-5".to_owned()))
                .error(Some("token vencido".to_owned()))
                .stderr(Some(STDERR.to_owned()))
                .exit_code(Some(1))
                .input_tokens(1_200)
                .cache_write_tokens(300)
                .cache_read_tokens(50)
                .output_tokens(80)
        })
        .create()
        .await
}

fn run_url(world: &World, channel: &Channel, run: &Run) -> String {
    format!(
        "/workspaces/{}/channels/{}/runs/{}",
        world.workspace.id, channel.id, run.id
    )
}

fn messages_url(world: &World, channel: &Channel) -> String {
    format!("/workspaces/{}/channels/{}/messages", world.workspace.id, channel.id)
}

/// A new active `Member` of the `Workspace` that takes part in no `Channel`.
async fn member_in(workspace: &Workspace, name: &'static str) -> laravel::Result<User> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .create()
        .await?;

    Ok(user)
}

async fn channel_of(world: &World, visibility: ChannelVisibility) -> laravel::Result<Channel> {
    let channel = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(move |channel, _| channel.visibility(visibility))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &world.member, &channel).await).await?;

    Channel::find_or_fail(channel.id).await
}

#[laravel::test]
async fn a_reader_of_the_conversation_gets_the_details_of_a_failed_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let run = failed(&agent, &world.general, 100).await?;

    app.get(run_url(&world, &world.general, &run))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("run.status", "failed")
        .assert_json_path("run.trigger", "message")
        .assert_json_path("run.agent_name", "nora")
        .assert_json_path("run.device_name", "mac-da-ana")
        .assert_json_path("run.model", "claude-haiku-5-5")
        .assert_json_path("run.error", "token vencido")
        .assert_json_path("run.stderr", STDERR)
        .assert_json_path("run.exit_code", 1)
        .assert_json_path("run.tokens.input", 1_200)
        .assert_json_path("run.tokens.cache_write", 300)
        .assert_json_path("run.tokens.cache_read", 50)
        .assert_json_path("run.tokens.output", 80);

    Ok(())
}

#[laravel::test]
async fn a_member_outside_a_private_channel_gets_404_for_its_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let private = channel_of(&world, ChannelVisibility::Private).await?;
    let run = failed(&agent, &private, 100).await?;
    let outsider = member_in(&world.workspace, "Bia").await?;

    app.get(run_url(&world, &private, &run))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(run_url(&world, &private, &run))
        .acting_as(&world.owner)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test]
async fn a_member_who_reads_a_public_channel_without_joining_gets_the_details(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let public = channel_of(&world, ChannelVisibility::Public).await?;
    let run = failed(&agent, &public, 100).await?;
    let visitor = member_in(&world.workspace, "Bia").await?;

    app.get(run_url(&world, &public, &run))
        .acting_as(&visitor)
        .await
        .assert_ok()
        .assert_json_path("run.stderr", STDERR)
        .assert_json_path("run.retry_block", "not_participant");

    Ok(())
}

#[laravel::test]
async fn the_run_of_a_private_channel_does_not_open_by_the_link_of_a_public_one(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let public = channel_of(&world, ChannelVisibility::Public).await?;
    let private = channel_of(&world, ChannelVisibility::Private).await?;
    let run = failed(&agent, &private, 100).await?;
    let visitor = member_in(&world.workspace, "Bia").await?;

    app.get(run_url(&world, &public, &run))
        .acting_as(&visitor)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_run_keeps_the_cli_and_the_model_of_its_start(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("nora", "/r").await?;
    update!(agent {
        model: Some("claude-haiku-5-5".to_owned()),
    })
    .await?;
    let mut daemon = FakeDaemon::connect(&world.device, Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");
    world.say(&app, &world.general, "@nora oi").await.assert_status(201);
    daemon.recv().await.expect("the Run starts");

    update!(agent {
        model: Some("claude-opus-5-5".to_owned()),
    })
    .await?;

    let run = runs_of(&agent).await?.pop().or_abort(500)?;
    assert_eq!(run.status, RunStatus::Running);
    assert_eq!(run.cli, agent.cli);
    assert_eq!(run.model.as_deref(), Some("claude-haiku-5-5"));

    Ok(())
}

#[laravel::test]
async fn a_user_of_another_workspace_gets_404_for_the_run(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let run = failed(&agent, &world.general, 100).await?;
    let stranger = User::factory().create().await?;
    let other = db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;

    app.get(run_url(&world, &world.general, &run))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(format!(
        "/workspaces/{}/channels/{}/runs/{}",
        other.id, world.general.id, run.id
    ))
    .acting_as(&stranger)
    .await
    .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_stderr_stays_in_the_details_and_out_of_the_messages_and_the_stream(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let run = failed(&agent, &world.general, 100).await?;

    app.get(messages_url(&world, &world.general))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_dont_see("fim-do-stderr-marca");

    let payload = serde_json::to_string(&RunPayload::new(&run, 0)).expect("the payload serializes");
    assert!(!payload.contains("stderr"), "the stream carries no stderr: {payload}");
    assert!(!payload.contains("fim-do-stderr-marca"));

    Ok(())
}

#[laravel::test]
async fn the_details_name_the_trigger_of_a_firing_and_of_a_task(app: Application) -> laravel::Result<()> {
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
        .state(move |run, _| run.status(RunStatus::Completed).routine_id(routine.id))
        .create()
        .await?;
    let moved = create!(Message {
        channel_id: world.general.id,
        member_id: Some(world.member.id),
        sequence: 101,
        body: "Tarefa movida para Feito",
        notice: Some(Json(Notice::TaskMoved { to: "Feito".to_owned() })),
    })
    .await?;
    let reply = create!(Message {
        channel_id: world.general.id,
        agent_id: agent.id,
        sequence: 102,
        body: "",
    })
    .await?;
    let task = Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &world.general)
        .for_(Run::message, &reply)
        .state(|run, _| run.status(RunStatus::Completed))
        .create()
        .await?;
    create!(RunTrigger {
        run_id: task.id,
        message_id: moved.id,
    })
    .await?;

    app.get(run_url(&world, &world.general, &firing))
        .acting_as(&world.owner)
        .await
        .assert_json_path("run.trigger", "firing");
    app.get(run_url(&world, &world.general, &task))
        .acting_as(&world.owner)
        .await
        .assert_json_path("run.trigger", "task");

    Ok(())
}

#[laravel::test]
async fn the_shell_offers_the_copy_of_the_details_by_default(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.run_copy", true);

    Ok(())
}

#[laravel::test(app = app::testing::without_run_copy)]
async fn with_the_run_copy_flag_off_the_shell_says_so(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.run_copy", false);

    Ok(())
}
