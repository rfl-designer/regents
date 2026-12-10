use crate::support;

use app::actions::budgets;
use app::actions::channels::join_channel;
use app::actions::devices::revoke_device;
use app::actions::workspaces::create_workspace;
use app::models::{
    Agent, BudgetWindow, Channel, ChannelVisibility, ConversationKind, Device, DeviceGrant, Member, Message, Run,
    RunStatus, RunTrigger, User, Workspace, window_start,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::{Timestamp, ToSpan};
use serde_json::Value;
use support::world::{World, world};

/// The keys a row of the "Runs" tab of a `Device` may carry: metadata only, never the content or the `stderr`.
const DEVICE_ROW_KEYS: &[&str] = &[
    "id",
    "agent_name",
    "status",
    "trigger",
    "scope",
    "created_at",
    "retry",
    "started_at",
    "finished_at",
    "triggered_at",
    "tokens",
    "href",
    "details_url",
    "error",
    "asked",
    "last_retry",
];

/// A `Run` of `agent` in `channel` that ended with `status`, with its reply `Message` and its token counts.
async fn run_in(agent: &Agent, channel: &Channel, status: RunStatus, sequence: i64) -> laravel::Result<Run> {
    run_triggered(agent, channel, status, sequence, None).await
}

/// `run_in`, triggered at `triggered_at` instead of now.
async fn run_triggered(
    agent: &Agent,
    channel: &Channel,
    status: RunStatus,
    sequence: i64,
    triggered_at: Option<Timestamp>,
) -> laravel::Result<Run> {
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
        .state(move |run, _| {
            let run = run
                .status(status)
                .agent_name("nora".to_owned())
                .device_name("mac-da-ana".to_owned())
                .error(Some("token vencido".to_owned()))
                .stderr(Some("apiKeyHelper falhou: token vencido".to_owned()))
                .input_tokens(1_200)
                .cache_write_tokens(300)
                .cache_read_tokens(50)
                .output_tokens(80);
            match triggered_at {
                Some(at) => run.triggered_at(at),
                None => run,
            }
        })
        .create()
        .await
}

fn runs_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}/runs", world.workspace.id, agent.id)
}

fn device_runs_url(world: &World) -> String {
    format!("/workspaces/{}/devices/{}/runs", world.workspace.id, world.device.id)
}

fn device_url(world: &World) -> String {
    format!("/workspaces/{}/devices/{}", world.workspace.id, world.device.id)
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

/// A `Thread` of the private `root`; a reader reads it through the root.
async fn thread_of(world: &World, root: &Channel) -> laravel::Result<Channel> {
    let root_id = root.id;
    Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(move |channel, _| channel.kind(ConversationKind::Thread).root_channel_id(Some(root_id)))
        .create()
        .await
}

#[laravel::test]
async fn a_reader_counts_only_the_runs_of_the_conversations_it_reads(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let private = channel_of(&world, ChannelVisibility::Private).await?;
    let private_thread = thread_of(&world, &private).await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;
    run_in(&agent, &world.general, RunStatus::Failed, 101).await?;
    run_in(&agent, &private, RunStatus::Completed, 100).await?;
    run_in(&agent, &private_thread, RunStatus::Completed, 100).await?;
    let outsider = member_in(&world.workspace, "Bia").await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 4);
    app.get(runs_url(&world, &agent))
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 2);

    Ok(())
}

#[laravel::test]
async fn a_row_of_a_conversation_the_member_reads_links_to_its_message(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let run = run_in(&agent, &world.general, RunStatus::Failed, 100).await?;
    let channel = world.general.id;
    let workspace = world.workspace.id;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("runs.0.id", run.id)
        .assert_json_path("runs.0.status", "failed")
        .assert_json_path("runs.0.trigger", "message")
        .assert_json_path("runs.0.scope", format!("#{}", world.general.name))
        .assert_json_path("runs.0.tokens", 1_580)
        .assert_json_path(
            "runs.0.href",
            format!(
                "/workspaces/{workspace}/channels/{channel}?message={message}#message-{message}",
                message = run.message_id
            ),
        )
        .assert_json_path(
            "runs.0.details_url",
            format!("/workspaces/{workspace}/channels/{channel}/runs/{}", run.id),
        )
        .assert_json_path("runs.0.error", "token vencido")
        .assert_json_path("runs.0.retry", false);

    Ok(())
}

#[laravel::test]
async fn a_run_of_another_workspace_or_a_stranger_gets_404(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;
    let stranger = User::factory().state(|user, _| user.name("Caio")).create().await?;
    let other = db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1);
    app.get(runs_url(&world, &agent))
        .acting_as(&stranger)
        .await
        .assert_not_found();
    app.get(format!("/workspaces/{}/agents/{}/runs", other.id, agent.id))
        .acting_as(&stranger)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_status_filter_keeps_only_the_runs_of_that_status(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Failed, 100).await?;
    run_in(&agent, &world.general, RunStatus::Failed, 101).await?;
    run_in(&agent, &world.general, RunStatus::Completed, 102).await?;

    app.get(format!("{}?status=failed", runs_url(&world, &agent)))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 2);
    app.get(format!("{}?status=completed", runs_url(&world, &agent)))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1);

    Ok(())
}

#[laravel::test]
async fn the_runs_come_fifty_to_a_page_with_a_flag_for_the_next(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    for sequence in 100..151 {
        run_in(&agent, &world.general, RunStatus::Completed, sequence).await?;
    }

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 50)
        .assert_json_path("has_more", true);
    app.get(format!("{}?page=2", runs_url(&world, &agent)))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1)
        .assert_json_path("has_more", false);

    Ok(())
}

#[laravel::test]
async fn a_retry_comes_first_and_says_it_is_one_although_its_request_is_older(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let yesterday: Timestamp = laravel::now().minus(24.hours()).into();
    let old = run_triggered(&agent, &world.general, RunStatus::Failed, 100, Some(yesterday)).await?;
    let other = run_in(&agent, &world.general, RunStatus::Completed, 101).await?;
    let mut retry = run_triggered(&agent, &world.general, RunStatus::Completed, 102, Some(yesterday)).await?;
    update!(retry { retry_of_id: old.id }).await?;

    for url in [runs_url(&world, &agent), device_runs_url(&world)] {
        app.get(url)
            .acting_as(&world.owner)
            .await
            .assert_ok()
            .assert_json_path("runs.0.id", retry.id)
            .assert_json_path("runs.0.retry", true)
            .assert_json_path("runs.1.id", other.id)
            .assert_json_path("runs.2.id", old.id);
    }

    Ok(())
}

#[laravel::test]
async fn a_failed_run_says_how_its_last_retry_ended_outside_its_conversation(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let failed = run_in(&agent, &world.general, RunStatus::Failed, 100).await?;
    let mut again = run_in(&agent, &world.general, RunStatus::Failed, 101).await?;
    update!(again { retry_of_id: failed.id }).await?;
    let mut done = run_in(&agent, &world.general, RunStatus::Completed, 102).await?;
    update!(done { retry_of_id: again.id }).await?;
    let failures = format!("{}?status=failed", runs_url(&world, &agent));
    let panel = format!(
        "/workspaces/{}/channels/{}/runs/{}",
        world.workspace.id, world.general.id, failed.id
    );
    let reply = format!("#message-{}", done.message_id);

    // The retry of the retry answered the first request too.
    app.get(&failures)
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 2)
        .assert_json_path("runs.0.last_retry.status", "completed")
        .assert_json_path("runs.1.id", failed.id)
        .assert_json_path("runs.1.last_retry.status", "completed")
        .assert_json_path_where::<String>("runs.1.last_retry.href", |href| href.ends_with(&reply));
    app.get(&panel)
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("run.last_retry.status", "completed")
        .assert_json_path("run.last_retry.message_id", done.message_id);

    // A deleted reply leaves the `Run` before it, as in the conversation.
    let mut reply = Message::find_or_fail(done.message_id).await?;
    update!(reply {
        deleted_at: Some(laravel::now())
    })
    .await?;
    app.get(&failures)
        .acting_as(&world.owner)
        .await
        .assert_json_path("runs.0.last_retry", Value::Null)
        .assert_json_path("runs.1.last_retry.status", "failed");

    Ok(())
}

#[laravel::test]
async fn a_row_says_what_was_asked_in_one_line(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let run = run_in(&agent, &world.general, RunStatus::Failed, 100).await?;
    let mut request = create!(Message {
        channel_id: world.general.id,
        member_id: world.member.id,
        sequence: 99,
        body: format!("@nora **resuma**\no [plano](https://x.test) {}", "a".repeat(200)),
    })
    .await?;
    create!(RunTrigger {
        run_id: run.id,
        message_id: request.id,
    })
    .await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path_where::<String>("runs.0.asked", |asked| {
            asked.starts_with("@nora resuma o plano aaa") && asked.chars().count() == 140
        });
    update!(request {
        deleted_at: Some(laravel::now())
    })
    .await?;
    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_json_path("runs.0.asked", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_device_owner_sees_every_run_of_the_device_as_metadata_only(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let hidden = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;
    run_in(&agent, &hidden, RunStatus::Failed, 100).await?;
    let notebook = Device::factory()
        .for_(Device::user, &world.owner)
        .state(|device, _| device.name("notebook"))
        .create()
        .await?;
    let notebook_grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &notebook)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/r"])
        .create()
        .await?;
    let other_agent = Agent::factory()
        .for_(Agent::workspace, &world.workspace)
        .for_(Agent::device_grant, &notebook_grant)
        .state(|agent, _| agent.name("ana").root("/r"))
        .create()
        .await?;
    run_in(&other_agent, &world.general, RunStatus::Completed, 101).await?;

    app.get(device_runs_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 2)
        .assert_json_path_where::<Vec<Value>>("runs", |rows| {
            rows.iter().all(|row| {
                row.as_object()
                    .is_some_and(|keys| keys.keys().all(|key| DEVICE_ROW_KEYS.contains(&key.as_str())))
            })
        })
        .assert_json_path_where::<Vec<Value>>("runs", |rows| {
            let unread: Vec<_> = rows.iter().filter(|row| row["href"].is_null()).collect();

            unread.len() == 1
                && ["error", "details_url", "asked", "last_retry"]
                    .iter()
                    .all(|key| unread[0][key].is_null())
        });

    Ok(())
}

#[laravel::test]
async fn a_member_who_does_not_own_the_device_gets_404_for_its_runs_and_page(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Failed, 100).await?;
    let outsider = member_in(&world.workspace, "Bia").await?;

    app.get(device_runs_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1);
    app.get(device_runs_url(&world))
        .acting_as(&outsider)
        .await
        .assert_not_found();
    app.get(device_url(&world))
        .acting_as(&outsider)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_revoked_device_still_opens_for_its_owner_with_its_runs(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Failed, 100).await?;
    revoke_device(&world.device).await?;

    app.get(device_url(&world)).acting_as(&world.owner).await.assert_ok();
    app.get(device_runs_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1);

    Ok(())
}

#[laravel::test]
async fn the_totals_count_each_status_and_sum_the_tokens_whatever_the_filter(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;
    run_in(&agent, &world.general, RunStatus::Completed, 101).await?;
    run_in(&agent, &world.general, RunStatus::Failed, 102).await?;

    app.get(format!("{}?status=failed", runs_url(&world, &agent)))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1)
        .assert_json_path("totals.window", "weekly")
        .assert_json_count_at("totals.statuses", 2)
        .assert_json_path("totals.statuses.0.status", "completed")
        .assert_json_path("totals.statuses.0.count", 2)
        .assert_json_path("totals.statuses.1.status", "failed")
        .assert_json_path("totals.statuses.1.count", 1)
        .assert_json_path("totals.tokens", 4_740);

    Ok(())
}

#[laravel::test]
async fn the_totals_of_a_reader_count_only_the_runs_of_the_conversations_it_reads(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let private = channel_of(&world, ChannelVisibility::Private).await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;
    run_in(&agent, &world.general, RunStatus::Failed, 101).await?;
    run_in(&agent, &private, RunStatus::Completed, 100).await?;
    let outsider = member_in(&world.workspace, "Bia").await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("totals.tokens", 4_740);
    app.get(runs_url(&world, &agent))
        .acting_as(&outsider)
        .await
        .assert_ok()
        .assert_json_path("totals.tokens", 3_160)
        .assert_json_path("totals.statuses.0.count", 1)
        .assert_json_path("totals.statuses.1.count", 1);

    Ok(())
}

#[laravel::test]
async fn a_run_outside_the_week_is_not_summed_in_the_agent_or_the_device_tab(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;
    run_triggered(
        &agent,
        &world.general,
        RunStatus::Completed,
        101,
        Some(laravel::now().minus(10.days()).timestamp()),
    )
    .await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 2)
        .assert_json_path("totals.tokens", 1_580)
        .assert_json_path("totals.statuses.0.count", 1);
    app.get(device_runs_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("totals.tokens", 1_580);

    Ok(())
}

#[laravel::test]
async fn an_agent_with_a_budget_sums_the_window_of_its_budget(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    budgets::set_agent(&world.owner, &agent, (Some(100_000), Some(BudgetWindow::Monthly))).await?;
    let month = window_start(
        BudgetWindow::Monthly,
        laravel::now().timestamp(),
        &world.workspace.timezone,
    )?;
    run_triggered(
        &agent,
        &world.general,
        RunStatus::Completed,
        100,
        Some(month.checked_add(1.seconds()).expect("a valid instant")),
    )
    .await?;
    run_triggered(
        &agent,
        &world.general,
        RunStatus::Completed,
        101,
        Some(month.checked_sub(1.seconds()).expect("a valid instant")),
    )
    .await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 2)
        .assert_json_path("totals.window", "monthly")
        .assert_json_path("totals.tokens", 1_580);

    Ok(())
}

#[laravel::test(app = app::testing::without_run_totals)]
async fn with_the_run_totals_flag_off_the_tabs_have_no_totals(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    run_in(&agent, &world.general, RunStatus::Completed, 100).await?;

    app.get(runs_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("runs", 1)
        .assert_json_path_where::<Value>("totals", |totals| totals.is_null());
    app.get(device_runs_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path_where::<Value>("totals", |totals| totals.is_null());

    Ok(())
}
