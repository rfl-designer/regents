use crate::support;

use app::models::{
    AgentCli, Device, DeviceGrant, DeviceState, OnboardingStep, PairingRequest, Run, RunStatus, User, Workspace,
};
use app::support::tokens::normalize_user_code;
use laravel::db::Json;
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use regents_protocol::inventory::{CliInventory, Inventory};
use support::world::{World, world};

const HOST: &str = "vps-do-regents";

async fn guide(app: &Application, world: &World, user: &User) -> serde_json::Value {
    let response = app.get(world.channel_url(&world.general)).acting_as(user).await;

    response.assert_ok().assert_inertia().page().props["shell"]["onboarding"].clone()
}

fn steps(guide: &serde_json::Value, key: &str) -> Vec<String> {
    guide["steps"]
        .as_array()
        .expect("the steps")
        .iter()
        .filter(|step| step[key] == json!(true))
        .map(|step| step["id"].as_str().expect("an id").to_owned())
        .collect()
}

fn url(workspace: &Workspace) -> String {
    format!("/workspaces/{}/onboarding", workspace.id)
}

/// Starts a pairing as the daemon of `hostname` does, and returns the code it prints.
async fn start(app: &Application, hostname: &str) -> String {
    let response = app
        .post("/api/device/pairings")
        .json(json!({ "hostname": hostname, "platform": "linux", "daemon_version": "0.1.0" }))
        .await;

    response.assert_status(201).json()["user_code"]
        .as_str()
        .expect("a user code")
        .to_owned()
}

async fn completed_run(world: &World) -> laravel::Result<()> {
    let agent = world.agent("revisor", "/r").await?;
    Run::factory()
        .for_(Run::agent, &agent)
        .for_(Run::channel, &world.general)
        .state(|run, _| run.status(RunStatus::Completed))
        .create()
        .await?;

    Ok(())
}

#[laravel::test]
async fn the_guide_is_for_the_owner_and_follows_what_exists_in_the_workspace(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (member, _) = world.other_members().await?;

    assert!(guide(&app, &world, &member).await.is_null());

    let fresh = guide(&app, &world, &world.owner).await;
    assert_eq!(fresh["steps"].as_array().map(Vec::len), Some(5), "no host, no vps step");
    assert_eq!(steps(&fresh, "done"), ["device", "grant", "invitation"]);
    assert!(fresh["agent"].is_null() && fresh["vps"].is_null());

    let outside = world.agent_outside("fora", "/r/fora").await?;
    let with_agent = guide(&app, &world, &world.owner).await;
    assert_eq!(
        with_agent["agent"],
        json!({ "id": outside.id, "name": "fora", "in_general": false })
    );

    completed_run(&world).await?;
    let after_the_run = guide(&app, &world, &world.owner).await;
    assert_eq!(after_the_run["agent"]["name"], json!("revisor"));
    assert_eq!(steps(&after_the_run, "done").len(), 5);

    Ok(())
}

#[laravel::test(app = app::testing::installed_on_a_vps)]
async fn the_vps_step_shows_the_pending_code_and_ends_with_its_approval(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let waiting = guide(&app, &world, &world.owner).await;
    assert_eq!(waiting["vps"], json!({ "host": HOST, "request": null }));
    assert_eq!(steps(&waiting, "done"), ["device", "grant"]);

    start(&app, "outra-maquina").await;
    let code = start(&app, HOST).await;
    let asked = guide(&app, &world, &world.owner).await;
    assert_eq!(
        asked["vps"]["request"],
        json!({ "user_code": code, "platform": "linux" })
    );

    app.put(format!("/pairing-requests/{code}"))
        .from(&world.channel_url(&world.general))
        .acting_as(&world.owner)
        .await
        .assert_redirect_to(world.channel_url(&world.general));
    let approved = guide(&app, &world, &world.owner).await;
    assert_eq!(steps(&approved, "done"), ["vps", "device", "grant"]);
    assert!(approved["vps"]["request"].is_null());
    assert_eq!(approved["devices"][1]["connected_once"], json!(false));

    Device::query().filter(Device::id.eq(world.device.id)).delete().await?;
    let only_the_vps = guide(&app, &world, &world.owner).await;
    assert_eq!(steps(&only_the_vps, "done"), ["vps"], "the VPS is not the other Device");

    Ok(())
}

#[laravel::test(app = app::testing::installed_on_a_vps)]
async fn only_the_first_user_of_the_instance_gets_the_vps_step(app: Application) -> laravel::Result<()> {
    User::factory().create().await?;
    let world = world().await?;

    assert!(guide(&app, &world, &world.owner).await["vps"].is_null());

    Ok(())
}

#[laravel::test]
async fn a_code_is_checked_and_refused_inside_the_guide(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let code = start(&app, HOST).await;
    let ask = |code: &str| app.get(format!("/pairing-requests/{code}")).acting_as(&user);

    ask(&code)
        .await
        .assert_json(json!({ "hostname": HOST, "platform": "linux", "user_code": code }));
    ask("AAAA-AAAA")
        .await
        .assert_invalid_messages(&[("code", "O código não confere.")]);

    let stored = normalize_user_code(&code).expect("a code");
    let mut request = PairingRequest::query()
        .filter(PairingRequest::user_code.eq(&stored))
        .first_or_fail()
        .await?;
    update!(request {
        created_at: laravel::now().timestamp() - 11.minutes(),
    })
    .await?;
    let expired = [("code", "O código expirou. Rode regents-device pair de novo.")];
    ask(&code).await.assert_invalid_messages(&expired);
    app.put(format!("/pairing-requests/{code}"))
        .acting_as(&user)
        .json(json!({}))
        .await
        .assert_invalid_messages(&expired);
    assert_eq!(Device::query().count().await?, 0);

    Ok(())
}

#[laravel::test]
async fn the_owner_leaves_steps_for_later_and_hides_the_guide_after_the_first_run(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let put = |user: &User| {
        app.put(url(&world.workspace))
            .acting_as(user)
            .json(json!({ "deferred": ["invitation", "grant", "run"] }))
    };
    put(&world.owner).await.assert_redirect();
    let guided = guide(&app, &world, &world.owner).await;
    assert_eq!(
        steps(&guided, "deferred"),
        ["invitation"],
        "a step that is done is not for later"
    );
    let stored = Workspace::find_or_fail(world.workspace.id).await?.onboarding_deferred.0;
    assert!(!stored.contains(&OnboardingStep::Run));

    let hide = |user: &User| app.delete(url(&world.workspace)).acting_as(user);
    hide(&world.owner).await.assert_status(409);
    completed_run(&world).await?;
    hide(&world.owner).await.assert_redirect();
    assert_eq!(guide(&app, &world, &world.owner).await["hidden"], json!(true));

    let (member, _) = world.other_members().await?;
    put(&member).await.assert_forbidden();
    hide(&member).await.assert_forbidden();
    assert!(
        guide(&app, &world, &world.owner).await.is_null(),
        "hidden, and the second Member ended the last step"
    );

    Ok(())
}

#[laravel::test]
async fn a_grant_takes_its_budget_along_and_refuses_one_without_a_window(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let device = Device::factory()
        .for_(Device::user, &world.owner)
        .online()
        .with_roots(&["/a"])
        .create()
        .await?;
    let base = format!("/workspaces/{}/devices/{}/grants", world.workspace.id, device.id);
    let post = |body: serde_json::Value| app.post(&base).acting_as(&world.owner).json(body);

    post(json!({ "folders": ["/a"], "budget_tokens": 5000 }))
        .await
        .assert_invalid_messages(&[("budget_window", "Escolha a janela do Budget.")]);
    assert_eq!(DeviceGrant::query().count().await?, 1);

    post(json!({ "folders": ["/a"], "budget_tokens": 5000, "budget_window": "daily" }))
        .await
        .assert_redirect();
    let grant = DeviceGrant::query()
        .filter(DeviceGrant::device_id.eq(device.id))
        .first_or_fail()
        .await?;
    assert_eq!(grant.budget_tokens, Some(5000));

    Ok(())
}

#[laravel::test]
async fn the_first_agent_of_the_guide_leads_to_the_general_channel(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut device = Device::find_or_fail(world.device.id).await?;
    update!(device {
        state: DeviceState::Online,
        inventory: Json(Inventory {
            claude: CliInventory {
                installed: true,
                version: Some("2.0.1".to_owned()),
                logged_in: true,
            },
            ..Default::default()
        }),
    })
    .await?;

    app.post(format!("/workspaces/{}/agents", world.workspace.id))
        .acting_as(&world.owner)
        .json(json!({
            "name": "revisor",
            "device_grant_id": world.grant.id,
            "root": "/r",
            "cli": AgentCli::Claude,
            "kit": { "shape": "square", "color": "pink", "eyes": "grain" },
            "invite_default": true,
            "first_run": true,
        }))
        .await
        .assert_redirect_to(world.channel_url(&world.general));

    Ok(())
}

#[laravel::test]
async fn the_maestro_counts_as_the_first_agent_once_it_has_a_device(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let unbound = guide(&app, &world, &world.owner).await;
    assert!(unbound["agent"].is_null(), "an unbound maestro never runs");

    world.bind_maestro().await?;
    let bound = guide(&app, &world, &world.owner).await;
    assert_eq!(bound["agent"]["name"], json!("maestro"));
    assert!(steps(&bound, "done").contains(&"agent".to_owned()));

    Ok(())
}
