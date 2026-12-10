use crate::support;

use app::models::{Agent, BudgetWindow, Device, DeviceGrant, Member, MemberRole, Run, RunStatus, User};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;
use support::world::{World, world};

async fn member_as(world: &World, role: MemberRole) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    Member::factory()
        .for_(Member::workspace, &world.workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok(user)
}

async fn with_budget(agent: &Agent, tokens: i64, window: BudgetWindow) -> laravel::Result<()> {
    let mut agent = Agent::find_or_fail(agent.id).await?;
    update!(agent {
        budget_tokens: Some(tokens),
        budget_window: Some(window),
    })
    .await?;

    Ok(())
}

async fn grant_with_budget(grant: &DeviceGrant, tokens: i64) -> laravel::Result<()> {
    let mut grant = DeviceGrant::find_or_fail(grant.id).await?;
    update!(grant {
        budget_tokens: Some(tokens),
        budget_window: Some(BudgetWindow::Weekly),
    })
    .await?;

    Ok(())
}

/// A `Run` of the `Agent` a second ago: 1 000 input, 200 cache write and 300 output count; 50 000 cache read stay out.
async fn spent(agent: &Agent) -> laravel::Result<()> {
    Run::factory()
        .for_(Run::agent, agent)
        .state(|run, _| {
            run.status(RunStatus::Completed)
                .input_tokens(1_000)
                .cache_write_tokens(200)
                .cache_read_tokens(50_000)
                .output_tokens(300)
                .triggered_at(laravel::now().minus(1.seconds()))
        })
        .create()
        .await?;

    Ok(())
}

fn agent_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id)
}

fn agent_budget_url(world: &World, agent: &Agent) -> String {
    format!("{}/budget", agent_url(world, agent))
}

fn grant_budget_url(world: &World, device: &Device, grant: &DeviceGrant) -> String {
    format!(
        "/workspaces/{}/devices/{}/grants/{}/budget",
        world.workspace.id, device.id, grant.id
    )
}

fn devices_url(world: &World) -> String {
    format!("/workspaces/{}/devices", world.workspace.id)
}

async fn agent_budget(agent: &Agent) -> laravel::Result<(Option<i64>, Option<BudgetWindow>)> {
    let agent = Agent::find_or_fail(agent.id).await?;

    Ok((agent.budget_tokens, agent.budget_window))
}

async fn grant_budget(grant: &DeviceGrant) -> laravel::Result<(Option<i64>, Option<BudgetWindow>)> {
    let grant = DeviceGrant::find_or_fail(grant.id).await?;

    Ok((grant.budget_tokens, grant.budget_window))
}

#[laravel::test]
async fn the_agent_page_shows_every_member_the_consumption_ceiling_and_turn_without_cache_read(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    with_budget(&agent, 12_000, BudgetWindow::Daily).await?;
    spent(&agent).await?;
    let plain = member_as(&world, MemberRole::Member).await?;

    for user in [&world.owner, &plain] {
        app.get(agent_url(&world, &agent))
            .acting_as(user)
            .await
            .assert_inertia()
            .equals("budget.used", 1_500)
            .equals("budget.limit", 12_000)
            .equals("budget.window", "daily")
            .equals("budget.resets_when", "às 00:00");
    }

    Ok(())
}

#[laravel::test]
async fn an_agent_without_budget_has_none_in_the_payload(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;

    app.get(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("budget", json!(null))
        .equals("grant_budget", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_grant_numbers_reach_owner_and_admin_but_not_a_plain_member(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    grant_with_budget(&world.grant, 40_000).await?;
    spent(&agent).await?;
    let admin = member_as(&world, MemberRole::Admin).await?;
    let plain = member_as(&world, MemberRole::Member).await?;

    for user in [&world.owner, &admin] {
        app.get(agent_url(&world, &agent))
            .acting_as(user)
            .await
            .assert_inertia()
            .equals("grant_budget.used", 1_500)
            .equals("grant_budget.limit", 40_000)
            .equals("grant_budget.window", "weekly");
    }
    app.get(agent_url(&world, &agent))
        .acting_as(&plain)
        .await
        .assert_inertia()
        .equals("grant_budget", json!(null));

    Ok(())
}

#[laravel::test]
async fn the_devices_page_shows_the_grant_budget_to_the_device_owner_only(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    grant_with_budget(&world.grant, 40_000).await?;
    spent(&agent).await?;

    app.get(devices_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("devices.0.grants.0.budget.used", 1_500)
        .equals("devices.0.grants.0.budget.limit", 40_000)
        .equals("devices.0.grants.0.budget.window", "weekly");
    let admin = member_as(&world, MemberRole::Admin).await?;
    app.get(devices_url(&world))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("devices", 0);

    Ok(())
}

#[laravel::test]
async fn owner_and_admin_set_the_agent_budget_and_a_plain_member_gets_403(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    let admin = member_as(&world, MemberRole::Admin).await?;
    let plain = member_as(&world, MemberRole::Member).await?;

    app.put(agent_budget_url(&world, &agent))
        .acting_as(&plain)
        .json(json!({ "budget_tokens": 5_000, "budget_window": "daily" }))
        .await
        .assert_status(403);
    assert_eq!(agent_budget(&agent).await?, (None, None));

    app.put(agent_budget_url(&world, &agent))
        .acting_as(&admin)
        .json(json!({ "budget_tokens": 5_000, "budget_window": "daily" }))
        .await
        .assert_redirect_to(agent_url(&world, &agent));
    assert_eq!(agent_budget(&agent).await?, (Some(5_000), Some(BudgetWindow::Daily)));

    app.put(agent_budget_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": 1_000_000_000, "budget_window": "monthly" }))
        .await
        .assert_redirect_to(agent_url(&world, &agent));
    assert_eq!(
        agent_budget(&agent).await?,
        (Some(1_000_000_000), Some(BudgetWindow::Monthly))
    );

    Ok(())
}

#[laravel::test]
async fn clearing_the_ceiling_removes_the_budget(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    with_budget(&agent, 5_000, BudgetWindow::Weekly).await?;

    app.put(agent_budget_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": null, "budget_window": "weekly" }))
        .await
        .assert_redirect_to(agent_url(&world, &agent));

    assert_eq!(agent_budget(&agent).await?, (None, None));

    Ok(())
}

#[laravel::test]
async fn a_ceiling_out_of_range_or_without_window_is_refused_and_nothing_changes(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    with_budget(&agent, 5_000, BudgetWindow::Daily).await?;

    for tokens in [999, 1_000_000_001, 0, -5] {
        app.put(agent_budget_url(&world, &agent))
            .acting_as(&world.owner)
            .json(json!({ "budget_tokens": tokens, "budget_window": "daily" }))
            .await
            .assert_invalid_messages(&[("budget_tokens", "O teto vai de 1.000 a 1.000.000.000 tokens.")]);
    }
    app.put(agent_budget_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": 8_000 }))
        .await
        .assert_invalid_messages(&[("budget_window", "Escolha a janela do Budget.")]);
    app.put(agent_budget_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": 8_000, "budget_window": "hourly" }))
        .await
        .assert_invalid_messages(&[("budget_window", "Escolha a janela do Budget.")]);

    assert_eq!(agent_budget(&agent).await?, (Some(5_000), Some(BudgetWindow::Daily)));

    Ok(())
}

#[laravel::test]
async fn a_ceiling_set_below_the_consumption_blocks_the_next_mention(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("nora", "/r").await?;
    spent(&agent).await?;

    app.put(agent_budget_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": 1_000, "budget_window": "daily" }))
        .await
        .assert_redirect_to(agent_url(&world, &agent));
    world.say(&app, &world.general, "@nora oi").await.assert_status(201);

    assert_eq!(support::world::runs_of(&agent).await?.len(), 1, "only the finished Run");

    Ok(())
}

#[laravel::test]
async fn the_agent_of_another_workspace_is_a_404_for_the_budget(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let other = support::world::world().await?;
    let agent = other.agent("nora", "/r").await?;

    app.put(format!("/workspaces/{}/agents/{}/budget", world.workspace.id, agent.id))
        .acting_as(&world.owner)
        .json(json!({ "budget_tokens": 5_000, "budget_window": "daily" }))
        .await
        .assert_status(404);
    assert_eq!(agent_budget(&agent).await?, (None, None));

    Ok(())
}

#[laravel::test]
async fn only_the_device_owner_sets_the_grant_budget(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let admin = member_as(&world, MemberRole::Admin).await?;
    let plain = member_as(&world, MemberRole::Member).await?;
    let url = grant_budget_url(&world, &world.device, &world.grant);
    let body = json!({ "budget_tokens": 90_000, "budget_window": "monthly" });

    for stranger in [&admin, &plain] {
        app.put(&url).acting_as(stranger).json(&body).await.assert_status(404);
    }
    assert_eq!(grant_budget(&world.grant).await?, (None, None));

    app.put(&url)
        .acting_as(&world.owner)
        .json(&body)
        .await
        .assert_redirect_to(devices_url(&world));
    assert_eq!(
        grant_budget(&world.grant).await?,
        (Some(90_000), Some(BudgetWindow::Monthly))
    );

    Ok(())
}

#[laravel::test]
async fn a_plain_member_sets_the_budget_of_their_own_grant_and_validation_applies(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let plain = member_as(&world, MemberRole::Member).await?;
    let device = Device::factory().for_(Device::user, &plain).online().create().await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/m"])
        .create()
        .await?;
    let url = grant_budget_url(&world, &device, &grant);

    app.put(&url)
        .acting_as(&plain)
        .json(json!({ "budget_tokens": 10, "budget_window": "daily" }))
        .await
        .assert_invalid_messages(&[("budget_tokens", "O teto vai de 1.000 a 1.000.000.000 tokens.")]);
    app.put(&url)
        .acting_as(&plain)
        .json(json!({ "budget_tokens": 2_000 }))
        .await
        .assert_invalid_messages(&[("budget_window", "Escolha a janela do Budget.")]);
    assert_eq!(grant_budget(&grant).await?, (None, None));

    app.put(&url)
        .acting_as(&plain)
        .json(json!({ "budget_tokens": 2_000, "budget_window": "daily" }))
        .await
        .assert_redirect_to(devices_url(&world));
    assert_eq!(grant_budget(&grant).await?, (Some(2_000), Some(BudgetWindow::Daily)));

    app.put(&url)
        .acting_as(&plain)
        .json(json!({ "budget_tokens": null, "budget_window": null }))
        .await
        .assert_redirect_to(devices_url(&world));
    assert_eq!(grant_budget(&grant).await?, (None, None));

    Ok(())
}
