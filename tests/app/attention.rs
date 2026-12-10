use crate::support;

use app::actions::channels::join_channel;
use app::actions::direct_messages::{DirectTarget, open_direct_message};
use app::actions::notification_levels::choose;
use app::actions::push_notifications::subscribe;
use app::actions::read_markers::advance;
use app::actions::workspaces::create_workspace;
use app::models::{
    Agent, BoardColumn, BudgetWindow, Channel, Device, DeviceGrant, Member, MemberRole, Message, NotificationLevel,
    Run, RunStatus, User,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use serde_json::json;
use support::browser::Browser;
use support::world::{World, world};

async fn person(world: &World, name: &'static str) -> laravel::Result<(User, Member)> {
    let user = User::factory().state(move |user, _| user.name(name)).create().await?;
    let member = Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(|member, _| member.role(MemberRole::Member))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &member, &world.general).await).await?;

    Ok((user, member))
}

async fn latest(channel: &Channel) -> laravel::Result<Message> {
    Message::query()
        .filter(Message::channel_id.eq(channel.id))
        .order_by(Message::sequence.desc())
        .first_or_fail()
        .await
}

#[laravel::test]
async fn an_unread_mention_is_an_item_until_the_read_marker_passes_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    world
        .say_as(&app, &bia, &world.general, "de novo @ana", laravel::str::uuid())
        .await
        .assert_status(201);

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 1)
        .equals("shell.attention_items.0.kind", "mention")
        .equals("shell.attention_items.0.count", 2)
        .equals("shell.attention_items.0.label", "#geral")
        .equals("shell.attention_total", 1);

    advance(&world.member, &world.general, &latest(&world.general).await?).await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 0)
        .equals("shell.attention_total", 0);

    Ok(())
}

#[laravel::test]
async fn nothing_silences_a_mention_and_a_direct_message_follows_its_level(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member) = person(&world, "Bia").await?;
    let direct = open_direct_message(&bia_member, DirectTarget::Member(world.member.clone())).await?;
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    world
        .say_as(&app, &bia, &direct, "psiu", laravel::str::uuid())
        .await
        .assert_status(201);

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 2)
        .equals("shell.attention_items.1.kind", "direct")
        .equals("shell.attention_items.1.channel_id", direct.id)
        .equals("shell.attention_items.1.count", 1)
        .equals("shell.attention_total", 2);

    choose(&world.member, &world.general, NotificationLevel::Nothing).await?;
    choose(&world.member, &direct, NotificationLevel::Nothing).await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 0);

    choose(&world.member, &direct, NotificationLevel::Mentions).await?;
    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 0);

    Ok(())
}

#[laravel::test]
async fn a_failed_run_is_an_item_for_its_origin_alone_until_the_read_marker_passes_the_reply(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, bia_member) = person(&world, "Bia").await?;
    let agent = world.agent("revisor", "/r").await?;
    world
        .say_as(&app, &bia, &world.general, "@revisor oi", laravel::str::uuid())
        .await
        .assert_status(201);
    let mut run = Run::query().filter(Run::agent_id.eq(agent.id)).first_or_fail().await?;
    update!(run {
        status: RunStatus::Failed,
        finished_at: laravel::now(),
    })
    .await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&bia)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 1)
        .equals("shell.attention_items.0.kind", "run_end")
        .equals("shell.attention_items.0.run_id", run.id)
        .equals("shell.attention_items.0.agent", "revisor")
        .equals("shell.attention_items.0.status", "failed");
    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 0);

    advance(
        &bia_member,
        &world.general,
        &Message::find_or_fail(run.message_id).await?,
    )
    .await?;
    app.get(world.channel_url(&world.general))
        .acting_as(&bia)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 0);

    Ok(())
}

async fn spent(agent: &Agent, input: i64) -> laravel::Result<()> {
    Run::factory()
        .for_(Run::agent, agent)
        .state(move |run, _| run.status(RunStatus::Completed).input_tokens(input))
        .create()
        .await?;

    Ok(())
}

#[laravel::test]
async fn a_budget_at_80_percent_is_an_item_for_whoever_sets_it_and_for_no_one_else(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    let agent = world.agent("nora", "/r").await?;
    let mut budgeted = Agent::find_or_fail(agent.id).await?;
    update!(budgeted {
        budget_tokens: Some(1_000),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;
    spent(&agent, 800).await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 1)
        .equals("shell.attention_items.0.kind", "budget")
        .equals("shell.attention_items.0.percent", 80)
        .equals("shell.attention_items.0.exhausted", false)
        .equals("shell.attention_items.0.name", "@nora");
    app.get(world.channel_url(&world.general))
        .acting_as(&bia)
        .await
        .assert_inertia()
        .has_count("shell.attention_items", 0);

    Ok(())
}

#[laravel::test]
async fn the_notice_to_enable_notifications_is_for_a_device_owner_with_no_browser_subscribed(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;

    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.enable_notifications", true);
    app.get(world.channel_url(&world.general))
        .acting_as(&bia)
        .await
        .assert_inertia()
        .equals("shell.enable_notifications", false);

    let browser = Browser::new();
    subscribe(
        &world.owner,
        "https://push.test/send/ana",
        &browser.p256dh,
        &browser.auth,
        "Chrome",
    )
    .await?;
    app.get(world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.enable_notifications", false);

    Ok(())
}

#[laravel::test]
async fn the_total_adds_the_items_of_every_workspace_and_the_current_one_matches_its_list(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);

    let second = db::transaction(async |tx| create_workspace(tx, &world.owner, "Segunda").await).await?;
    let device = Device::find_or_fail(world.device.id).await?;
    let grant = create!(DeviceGrant {
        device_id: device.id,
        workspace_id: second.id,
        folders: laravel::db::Json(vec!["/r".to_owned()]),
    })
    .await?;
    let agent = Agent::factory()
        .for_(Agent::workspace, &second)
        .for_(Agent::device_grant, &grant)
        .state(|agent, _| agent.name("duda").root("/r"))
        .create()
        .await?;
    let mut budgeted = agent.clone();
    update!(budgeted {
        budget_tokens: Some(100),
        budget_window: Some(BudgetWindow::Daily),
    })
    .await?;
    spent(&agent, 100).await?;

    let page = app.get(world.channel_url(&world.general)).acting_as(&world.owner).await;
    let props = page.assert_inertia();
    props
        .equals("shell.attention_total", 2)
        .has_count("shell.attention_by_workspace", 2)
        .contains(
            "shell.attention_by_workspace",
            json!({ "workspace_id": world.workspace.id, "count": 1 }),
        )
        .contains(
            "shell.attention_by_workspace",
            json!({ "workspace_id": second.id, "count": 1 }),
        )
        .has_count("shell.attention_items", 1);

    Ok(())
}

#[laravel::test]
async fn a_task_waiting_for_a_person_counts_in_the_total_with_the_other_items(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (bia, _) = person(&world, "Bia").await?;
    world
        .say_as(&app, &bia, &world.general, "oi @ana", laravel::str::uuid())
        .await
        .assert_status(201);
    let general = world.channel_url(&world.general);
    app.post(format!("{general}/board"))
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    app.post(format!("{general}/columns"))
        .acting_as(&world.owner)
        .json(json!({ "name": "Aprovação", "kind": "review" }))
        .await
        .assert_redirect();
    let approval = BoardColumn::query()
        .filter(BoardColumn::name.eq("Aprovação"))
        .first_or_fail()
        .await?;
    app.post(format!("{general}/tasks"))
        .acting_as(&world.owner)
        .json(json!({ "column_id": approval.id, "title": "Falta aprovar", "description": "Confira" }))
        .await
        .assert_redirect();

    app.get(&general)
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("shell.waiting_tasks", 1)
        .has_count("shell.attention_items", 1)
        .equals("shell.attention_total", 2)
        .contains(
            "shell.attention_by_workspace",
            json!({ "workspace_id": world.workspace.id, "count": 2 }),
        );

    Ok(())
}
