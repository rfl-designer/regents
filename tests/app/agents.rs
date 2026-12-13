use crate::support;

use std::collections::HashSet;

use app::actions::agents::{AgentChanges, AgentError, NewAgent, create_agent, update_agent};
use app::actions::device_grants::revoke_grant;
use app::actions::workspaces::create_workspace;
use app::events::AgentUpdated;
use app::models::{
    Agent, AgentActivity, AgentChannelParticipant, AgentCli, AgentColor, AgentEyes, AgentSession, AgentShape,
    AuditEvent, AuditSubject, AutonomyLevel, Device, DeviceGrant, DeviceState, Kit, Member, MemberRole, User,
    Workspace, is_valid_model,
};
use laravel::db::{self, Json};
use laravel::event;
use laravel::model::update;
use laravel::testing::prelude::*;
use regents_protocol::channel::{DaemonMessage, ServerMessage};
use regents_protocol::inventory::{CliInventory, Inventory};
use regents_protocol::run::{FinishResult, RunEvent, Tokens};
use support::fake_daemon::FakeDaemon;
use support::world::{World, world};

struct Setup {
    owner: User,
    workspace: Workspace,
    device: Device,
    grant: DeviceGrant,
}

fn inventory(installed: bool, logged_in: bool) -> Inventory {
    Inventory {
        mcp_servers: vec![],
        claude: CliInventory {
            installed,
            version: installed.then(|| "2.0.1".to_owned()),
            logged_in,
        },
        ..Default::default()
    }
}

async fn device_of(user: &User, installed: bool, logged_in: bool) -> laravel::Result<Device> {
    let mut device = Device::factory()
        .for_(Device::user, user)
        .online()
        .with_roots(&["/srv"])
        .create()
        .await?;
    update!(device {
        inventory: Json(inventory(installed, logged_in)),
    })
    .await?;

    Ok(device)
}

async fn setup() -> laravel::Result<Setup> {
    let owner = User::factory().create().await?;
    let workspace = db::transaction(async |tx| create_workspace(tx, &owner, "Orquestra").await).await?;
    let device = device_of(&owner, true, true).await?;
    let grant = grant_in(&device, &workspace, &["/srv/api", "/srv/web"]).await?;

    Ok(Setup {
        owner,
        workspace,
        device,
        grant,
    })
}

async fn grant_in(device: &Device, workspace: &Workspace, folders: &[&str]) -> laravel::Result<DeviceGrant> {
    DeviceGrant::factory()
        .for_(DeviceGrant::device, device)
        .for_(DeviceGrant::workspace, workspace)
        .with_folders(folders)
        .create()
        .await
}

async fn member_row(workspace: &Workspace, user: &User) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

async fn member_in(workspace: &Workspace, role: MemberRole) -> laravel::Result<(User, Member)> {
    let user = User::factory().create().await?;
    let member = Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok((user, member))
}

async fn agent_in(workspace: &Workspace, grant: &DeviceGrant) -> laravel::Result<Agent> {
    Agent::factory()
        .for_(Agent::workspace, workspace)
        .for_(Agent::device_grant, grant)
        .create()
        .await
}

fn kit(shape: AgentShape, color: AgentColor, eyes: AgentEyes) -> Kit {
    Kit { shape, color, eyes }
}

fn new_agent(grant: &DeviceGrant, name: &str, kit: Kit) -> NewAgent {
    NewAgent {
        name: name.to_owned(),
        description: None,
        instructions: None,
        device_grant_id: grant.id,
        root: "/srv/api".to_owned(),
        cli: AgentCli::Claude,
        model: None,
        kit,
        invite_default: false,
        autonomy: None,
    }
}

fn first_kit() -> Kit {
    kit(AgentShape::Square, AgentColor::Pink, AgentEyes::Grain)
}

fn second_kit() -> Kit {
    kit(AgentShape::Wide, AgentColor::Mint, AgentEyes::Moon)
}

async fn refusal(member: &Member, input: NewAgent) -> String {
    let actor = User::find_or_fail(member.user_id).await.expect("the member has a user");
    create_agent(&actor, member, input)
        .await
        .expect_err("the Agent should be refused")
        .to_string()
}

/// The `Agent`s of the `Workspace` that a `Member` created: all but the `Maestro`.
async fn agents_of(workspace: &Workspace) -> laravel::Result<Vec<Agent>> {
    Agent::query()
        .filter(Agent::workspace_id.eq(workspace.id) & Agent::is_maestro.eq(false))
        .order_by(Agent::id)
        .get()
        .await
}

fn agents_url(workspace: &Workspace) -> String {
    format!("/workspaces/{}/agents", workspace.id)
}

fn agent_url(workspace: &Workspace, agent: &Agent) -> String {
    format!("{}/{}", agents_url(workspace), agent.id)
}

fn inventory_url(workspace: &Workspace, grant: &DeviceGrant) -> String {
    format!("/workspaces/{}/device-grants/{}/inventory", workspace.id, grant.id)
}

fn body(grant: &DeviceGrant, name: &str, kit: &Kit) -> serde_json::Value {
    json!({
        "name": name,
        "device_grant_id": grant.id,
        "root": "/srv/api",
        "model": "",
        "kit": kit,
        "invite_default": true,
    })
}

#[laravel::test]
async fn a_plain_member_gets_403_and_an_admin_creates_with_the_grant_of_another_user(
    app: Application,
) -> laravel::Result<()> {
    let Setup { workspace, grant, .. } = setup().await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin).await?;

    app.get(format!("{}/create", agents_url(&workspace)))
        .acting_as(&plain)
        .await
        .assert_forbidden();
    app.post(agents_url(&workspace))
        .acting_as(&plain)
        .json(body(&grant, "revisor", &first_kit()))
        .await
        .assert_forbidden();
    assert!(agents_of(&workspace).await?.is_empty());

    let response = app
        .post(agents_url(&workspace))
        .acting_as(&admin)
        .json(body(&grant, "  Revisor ", &first_kit()))
        .await;

    let agents = agents_of(&workspace).await?;
    assert_eq!(agents.len(), 1);
    let agent = &agents[0];
    response.assert_redirect_to(agent_url(&workspace, agent));
    assert_eq!(
        (
            agent.name.as_str(),
            agent.device_grant_id,
            agent.root.as_str(),
            agent.model.clone(),
            agent.kit()
        ),
        ("revisor", Some(grant.id), "/srv/api", None, first_kit())
    );

    Ok(())
}

#[laravel::test]
async fn the_form_lists_the_active_grants_the_used_kits_and_a_free_suggestion(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let revoked = grant_in(&device, &workspace, &["/srv/web"]).await?;
    revoke_grant(&owner, &revoked).await?;
    let elsewhere = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    grant_in(&device, &elsewhere, &["/srv/x"]).await?;
    create_agent(
        &owner,
        &member_row(&workspace, &owner).await?,
        new_agent(&grant, "revisor", first_kit()),
    )
    .await
    .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let general = workspace.default_channel_id.expect("a default channel");

    let response = app
        .get(format!("{}/create", agents_url(&workspace)))
        .acting_as(&owner)
        .await;

    response.assert_ok();
    let form = response.json();
    assert_eq!(form["used_kits"], json!([first_kit()]));
    assert_eq!(form["instructions_limit"], json!(8192));
    assert_ne!(form["suggested_kit"], json!(first_kit()));
    assert!(form["form_id"].as_str().is_some_and(|id| !id.is_empty()));
    assert_eq!(form["default_channel"]["id"], json!(general));
    assert_eq!(
        form["grants"],
        json!([{
            "id": grant.id,
            "owner_name": owner.name,
            "folders": ["/srv/api", "/srv/web"],
            "autonomy_cap": "edits_allowed",
            "device": { "id": device.id, "name": device.name, "state": "online" },
            "inventory": {
                "claude": { "installed": true, "version": "2.0.1", "logged_in": true },
                "codex": { "installed": false, "version": null, "logged_in": false },
                "agy": { "installed": false, "version": null, "logged_in": false },
            },
        }])
    );

    Ok(())
}

#[laravel::test]
async fn an_agent_page_of_another_workspace_and_a_recheck_of_a_foreign_or_revoked_grant_are_404(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let other = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    let other_grant = grant_in(&device, &other, &["/srv/api"]).await?;
    let foreign_agent = agent_in(&other, &other_grant).await?;
    let revoked = grant_in(&device, &workspace, &["/srv/web"]).await?;
    revoke_grant(&owner, &revoked).await?;

    app.get(agent_url(&workspace, &foreign_agent))
        .acting_as(&owner)
        .await
        .assert_status(404);
    app.post(inventory_url(&workspace, &other_grant))
        .acting_as(&owner)
        .await
        .assert_status(404);
    app.post(inventory_url(&workspace, &revoked))
        .acting_as(&owner)
        .await
        .assert_status(404);
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;
    app.post(inventory_url(&workspace, &grant))
        .acting_as(&plain)
        .await
        .assert_forbidden();

    Ok(())
}

#[laravel::test]
async fn an_offline_device_or_a_missing_or_logged_out_claude_refuses_the_agent_with_its_message(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        mut device,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let attempt = || new_agent(&grant, "revisor", first_kit());

    update!(device {
        state: app::models::DeviceState::Offline,
    })
    .await?;
    assert_eq!(
        refusal(&member, attempt()).await,
        "O Device está offline. Inicie o daemon na máquina com regents-device service."
    );
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body(&grant, "revisor", &first_kit()))
        .await
        .assert_invalid_messages(&[(
            "form",
            "O Device está offline. Inicie o daemon na máquina com regents-device service.",
        )]);

    update!(device {
        state: app::models::DeviceState::Online,
        inventory: Json(inventory(false, false)),
    })
    .await?;
    assert_eq!(
        refusal(&member, attempt()).await,
        "O claude não está instalado no Device."
    );

    update!(device {
        inventory: Json(inventory(true, false)),
    })
    .await?;
    assert_eq!(
        refusal(&member, attempt()).await,
        "Rode claude e faça login na máquina."
    );

    update!(device {
        inventory: None::<Json<Inventory>>,
    })
    .await?;
    assert_eq!(
        refusal(&member, attempt()).await,
        "O claude não está instalado no Device."
    );
    assert!(agents_of(&workspace).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_codex_or_agy_agent_needs_its_own_cli_ready_and_keeps_the_choice(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        mut device,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let attempt = |cli| NewAgent {
        cli,
        ..new_agent(&grant, "revisor", first_kit())
    };
    let mut codex_body = body(&grant, "revisor", &first_kit());
    codex_body["cli"] = json!("codex");

    assert_eq!(
        refusal(&member, attempt(AgentCli::Codex)).await,
        "O codex não está instalado no Device."
    );
    assert_eq!(
        refusal(&member, attempt(AgentCli::Agy)).await,
        "O agy não está instalado no Device."
    );
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(codex_body.clone())
        .await
        .assert_invalid_messages(&[("cli", "O codex não está instalado no Device.")]);

    let mut both = inventory(true, true);
    both.codex = CliInventory {
        installed: true,
        version: Some("0.172.0".to_owned()),
        logged_in: false,
    };
    both.agy = CliInventory {
        installed: true,
        version: Some("1.5.19".to_owned()),
        logged_in: false,
    };
    update!(device {
        inventory: Json(both.clone()),
    })
    .await?;
    assert_eq!(
        refusal(&member, attempt(AgentCli::Codex)).await,
        "Rode codex login na máquina."
    );
    assert_eq!(
        refusal(&member, attempt(AgentCli::Agy)).await,
        "Rode agy e faça login na máquina."
    );

    both.codex.logged_in = true;
    update!(device { inventory: Json(both) }).await?;
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(codex_body)
        .await
        .assert_redirect();
    let created = agents_of(&workspace).await?;
    assert_eq!(created.len(), 1);
    assert_eq!(created[0].cli, AgentCli::Codex);

    Ok(())
}

#[laravel::test]
async fn a_revoked_foreign_or_unknown_grant_is_unavailable(_app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let other = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    let foreign = grant_in(&device, &other, &["/srv/api"]).await?;
    revoke_grant(&owner, &grant).await?;
    let unavailable = "Este DeviceGrant não está disponível.";

    assert_eq!(
        refusal(&member, new_agent(&grant, "revisor", first_kit())).await,
        unavailable
    );
    assert_eq!(
        refusal(&member, new_agent(&foreign, "revisor", first_kit())).await,
        unavailable
    );
    let mut unknown = new_agent(&grant, "revisor", first_kit());
    unknown.device_grant_id = grant.id + 1000;
    assert_eq!(refusal(&member, unknown).await, unavailable);
    assert!(agents_of(&workspace).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn a_repeated_kit_and_a_repeated_name_after_normalization_are_refused(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    create_agent(&owner, &member, new_agent(&grant, "Revisor", first_kit()))
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;

    assert_eq!(
        refusal(&member, new_agent(&grant, "revisor", second_kit())).await,
        "Já existe um Agent com este nome."
    );
    assert_eq!(
        refusal(&member, new_agent(&grant, "  REVISOR ", second_kit())).await,
        "Já existe um Agent com este nome."
    );
    assert_eq!(
        refusal(&member, new_agent(&grant, "tester", first_kit())).await,
        "Já existe um Agent com este visual."
    );
    assert_eq!(
        refusal(&member, new_agent(&grant, "dois nomes!", second_kit())).await,
        "Use letras, números e hífens."
    );
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body(&grant, "tester", &first_kit()))
        .await
        .assert_invalid_messages(&[("kit", "Já existe um Agent com este visual.")]);
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body(&grant, "revisor", &second_kit()))
        .await
        .assert_invalid_messages(&[("name", "Já existe um Agent com este nome.")]);
    assert_eq!(agents_of(&workspace).await?.len(), 1);

    let other = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    let other_grant = grant_in(&device_of(&owner, true, true).await?, &other, &["/srv/api"]).await?;
    create_agent(
        &owner,
        &member_row(&other, &owner).await?,
        new_agent(&other_grant, "revisor", first_kit()),
    )
    .await
    .map_err(|error| laravel::Error::msg(error.to_string()))?;

    Ok(())
}

#[laravel::test]
async fn inviting_to_the_default_channel_creates_the_participation_and_not_inviting_does_not(
    _app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let general = workspace.default_channel_id.expect("a default channel");
    let mut invited = new_agent(&grant, "convidado", first_kit());
    invited.invite_default = true;

    let invited = create_agent(&owner, &member, invited)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let alone = create_agent(&owner, &member, new_agent(&grant, "sozinho", second_kit()))
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;

    let participations = AgentChannelParticipant::query()
        .filter(AgentChannelParticipant::agent_id.is_in([invited.id, alone.id]))
        .get()
        .await?;
    assert_eq!(
        participations
            .iter()
            .map(|row| (row.channel_id, row.agent_id))
            .collect::<Vec<_>>(),
        vec![(general, invited.id)]
    );
    assert!(participations.iter().all(|row| row.agent_id != alone.id));

    Ok(())
}

#[laravel::test]
async fn the_root_stays_inside_a_folder_of_the_grant_and_the_model_is_checked(
    _app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let outside = "A raiz precisa ficar dentro de uma pasta do DeviceGrant.";
    let with_root = |root: &str| NewAgent {
        root: root.to_owned(),
        ..new_agent(&grant, "revisor", first_kit())
    };

    for refused in ["/srv", "/srv/apis", "/etc", "relativa", "/srv/api/../web", "/srv/api/"] {
        assert_eq!(refusal(&member, with_root(refused)).await, outside, "{refused:?}");
    }
    let mut bad_model = new_agent(&grant, "revisor", first_kit());
    bad_model.model = Some("opus 4".to_owned());
    assert_eq!(
        refusal(&member, bad_model).await,
        "Use letras, números, ponto, hífen, sublinhado e dois-pontos."
    );
    assert!(agents_of(&workspace).await?.is_empty());

    let mut inside = with_root("/srv/web/pacote");
    inside.model = Some("claude-opus-4:1m".to_owned());
    let agent = create_agent(&owner, &member, inside)
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    assert_eq!(
        (agent.root.as_str(), agent.model.as_deref()),
        ("/srv/web/pacote", Some("claude-opus-4:1m"))
    );

    assert!(is_valid_model("opus-4.1_x:y"));
    assert!(is_valid_model(&"a".repeat(100)));
    assert!(!is_valid_model(""));
    assert!(!is_valid_model(&"a".repeat(101)));
    assert!(!is_valid_model("a b"));
    assert!(!is_valid_model("a/b"));

    Ok(())
}

#[laravel::test]
async fn revoking_the_grant_pauses_its_active_agents_once_and_tells_the_active_members(
    _app: Application,
) -> laravel::Result<()> {
    let events = event::fake();
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;
    let (gone, _) = member_in(&workspace, MemberRole::Member).await?;
    Member::query()
        .filter(Member::user_id.eq(gone.id))
        .update()
        .removed_at(laravel::now())
        .await?;
    let kept = grant_in(&device, &workspace, &["/srv/web"]).await?;
    let paused = agent_in(&workspace, &grant).await?;
    let untouched = agent_in(&workspace, &kept).await?;

    revoke_grant(&owner, &grant).await?;

    let reloaded = |agent: &Agent| Agent::find_or_fail(agent.id);
    let first_pause = reloaded(&paused).await?.paused_at;
    assert!(first_pause.is_some());
    assert!(reloaded(&untouched).await?.paused_at.is_none());
    events.assert_dispatched_times::<AgentUpdated>(1);
    events.assert_dispatched_where::<AgentUpdated>(|event| {
        let mut users = event.recipient_user_ids.clone();
        users.sort_unstable();
        let mut expected = vec![owner.id, plain.id];
        expected.sort_unstable();
        (event.workspace_id, event.agent_id, event.paused, event.activity)
            == (workspace.id, paused.id, true, AgentActivity::Idle)
            && users == expected
    });

    revoke_grant(&owner, &grant).await?;

    assert_eq!(reloaded(&paused).await?.paused_at, first_pause);
    events.assert_dispatched_times::<AgentUpdated>(1);

    Ok(())
}

#[laravel::test]
async fn the_shell_lists_paused_agents_after_the_active_ones(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let gone = grant_in(&device, &workspace, &["/srv/web"]).await?;
    let zeta = Agent::factory()
        .for_(Agent::workspace, &workspace)
        .for_(Agent::device_grant, &grant)
        .state(|agent, _| agent.name("zeta").root("/srv/api/"))
        .create()
        .await?;
    let alpha = Agent::factory()
        .for_(Agent::workspace, &workspace)
        .for_(Agent::device_grant, &gone)
        .state(|agent, _| agent.name("alfa").root("/srv/web/pacote"))
        .create()
        .await?;
    revoke_grant(&owner, &gone).await?;

    let page = app
        .get(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&owner)
        .await;

    // The `Maestro` comes first by its name and has no `Device` yet.
    page.assert_inertia()
        .has_count("shell.agents", 3)
        .equals("shell.agents.0.name", "maestro")
        .equals("shell.agents.0.device", serde_json::Value::Null)
        .equals("shell.agents.1.id", zeta.id)
        .equals("shell.agents.1.paused", false)
        .equals("shell.agents.1.activity", "idle")
        .equals("shell.agents.1.cli", "claude")
        .equals("shell.agents.1.root_name", "api")
        .equals(
            "shell.agents.1.device",
            json!({ "id": device.id, "name": device.name, "state": "online" }),
        )
        .equals("shell.agents.2.id", alpha.id)
        .equals("shell.agents.2.paused", true)
        .equals("shell.agents.2.root_name", "pacote")
        .equals("shell.agents.2.kit", json!(alpha.kit()));

    Ok(())
}

#[laravel::test]
async fn the_agent_page_shows_the_header_and_the_pause_reason(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let agent = agent_in(&workspace, &grant).await?;

    app.get(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .component("agents/Show")
        .equals("agent.name", &agent.name)
        .equals("agent.paused", false)
        .equals("agent.paused_reason", json!(null))
        .equals("agent.model", json!(null))
        .equals("agent.root", "/work")
        .equals("agent.device", json!({ "name": device.name, "state": "online" }));

    revoke_grant(&owner, &grant).await?;

    app.get(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("agent.paused", true)
        .equals("agent.paused_reason", "DeviceGrant revogado");

    Ok(())
}

#[laravel::test]
async fn checking_again_returns_the_inventory_the_daemon_sends_and_records_it(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let mut daemon = FakeDaemon::connect(&device, app::actions::device_channel::Presence::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await;
    let fresh = inventory(true, false);

    let (response, asked) = tokio::join!(app.post(inventory_url(&workspace, &grant)).acting_as(&owner), async {
        let asked = daemon.recv().await;
        daemon
            .send(DaemonMessage::Inventory {
                inventory: fresh.clone(),
            })
            .await;
        asked
    });

    assert_eq!(asked, Some(ServerMessage::InventoryRefresh));
    response.assert_json(json!({
        "inventory": { "claude": { "installed": true, "version": "2.0.1", "logged_in": false } },
        "answered": true,
    }));
    assert_eq!(
        Device::find_or_fail(device.id).await?.inventory.map(|stored| stored.0),
        Some(fresh)
    );

    Ok(())
}

#[laravel::test]
async fn checking_again_without_a_connection_returns_the_last_recorded_inventory(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;

    app.post(inventory_url(&workspace, &grant))
        .acting_as(&owner)
        .await
        .assert_json(json!({
            "inventory": { "claude": { "installed": true, "version": "2.0.1", "logged_in": true } },
            "answered": false,
        }));

    Ok(())
}

#[laravel::test]
async fn the_devices_page_lists_the_active_agents_of_each_grant(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let agent = agent_in(&workspace, &grant).await?;

    app.get(format!("/workspaces/{}/devices", workspace.id))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals(
            "devices.0.grants.0.agents",
            json!([{ "id": agent.id, "name": agent.name, "autonomy": "edits_allowed" }]),
        );

    Ok(())
}

#[test]
fn the_same_seed_gives_the_same_kit_and_a_used_suggestion_gives_a_free_one() {
    let none = HashSet::new();
    let suggested = Kit::seeded("form-1", &none);

    assert_eq!(Kit::seeded("form-1", &none), suggested);
    assert_ne!(Kit::seeded("form-2", &none), suggested);

    let used = HashSet::from([suggested]);
    let next = Kit::seeded("form-1", &used);
    assert_ne!(next, suggested);
    assert!(!used.contains(&next));
}

#[test]
fn the_seed_walks_eyes_then_color_then_shape_and_every_kit_is_reachable() {
    let first = Kit::seeded("form-1", &HashSet::new());
    let mut used = HashSet::from([first]);
    let second = Kit::seeded("form-1", &used);
    assert_eq!((second.shape, second.color), (first.shape, first.color));
    assert_ne!(second.eyes, first.eyes);

    for _ in 0..(7 * 6 * 6 - 1) {
        let free = Kit::seeded("form-1", &used);
        assert!(used.insert(free), "{free:?} was already used");
    }
    assert_eq!(used.len(), 7 * 6 * 6);
}

#[test]
fn an_error_of_the_agent_action_is_not_a_database_error() {
    assert!(!matches!(AgentError::NameTaken, AgentError::Database(_)));
}

fn changes(agent: &Agent) -> AgentChanges {
    AgentChanges {
        name: agent.name.clone(),
        description: agent.description.clone(),
        model: agent.model.clone(),
        kit: agent.kit(),
        root: agent.root.clone(),
        autonomy: agent.autonomy,
        cli: None,
    }
}

fn edit_body(changes: &AgentChanges) -> serde_json::Value {
    json!({
        "name": changes.name,
        "description": changes.description,
        "model": changes.model,
        "kit": changes.kit,
        "root": changes.root,
        "autonomy": changes.autonomy,
    })
}

async fn owner_of(workspace_id: i64) -> laravel::Result<User> {
    let owner = Member::query()
        .filter(Member::workspace_id.eq(workspace_id) & Member::role.eq(MemberRole::Owner))
        .first_or_fail()
        .await?;

    User::find_or_fail(owner.user_id).await
}

async fn reloaded(agent: &Agent) -> laravel::Result<Agent> {
    Agent::find_or_fail(agent.id).await
}

async fn edit_refusal(agent: &Agent, input: AgentChanges) -> String {
    let actor = owner_of(agent.workspace_id).await.expect("the workspace has an owner");
    update_agent(&actor, agent, input)
        .await
        .expect_err("the edit should be refused")
        .to_string()
}

/// The `Agent` of the `World` in `general`, after one complete `Run` whose `claude` session is `native_session_id`.
async fn agent_with_session(
    world: &World,
    app: &Application,
    daemon: &mut FakeDaemon,
    native_session_id: &str,
) -> laravel::Result<Agent> {
    let agent = world.agent("revisor", "/r").await?;
    world.say(app, &world.general, "@revisor oi").await.assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };
    let event = |sequence, event| DaemonMessage::Event {
        run_id,
        sequence,
        event,
    };
    daemon
        .send(event(
            1,
            RunEvent::Started {
                native_session_id: native_session_id.to_owned(),
            },
        ))
        .await;
    daemon
        .send(event(
            2,
            RunEvent::Finished {
                result: FinishResult::Completed,
                exit_code: Some(0),
                error: None,
                tokens: Tokens {
                    input: 1,
                    cache_write: 1,
                    cache_read: 1,
                    output: 1,
                },
                stderr: None,
            },
        ))
        .await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence: 2 }));
    let session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id))
        .first_or_fail()
        .await?;
    assert_eq!(session.native_session_id.as_deref(), Some(native_session_id));

    Ok(agent)
}

async fn connected_daemon(world: &World) -> FakeDaemon {
    let mut daemon = FakeDaemon::connect(&world.device, Default::default());
    daemon.send(FakeDaemon::default_hello()).await;
    daemon.recv().await.expect("the server welcomes the daemon");

    daemon
}

#[laravel::test]
async fn a_plain_member_gets_403_on_edit_and_an_admin_edits_and_goes_back_to_the_agent(
    app: Application,
) -> laravel::Result<()> {
    let Setup { workspace, grant, .. } = setup().await?;
    let agent = agent_in(&workspace, &grant).await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;
    let (admin, _) = member_in(&workspace, MemberRole::Admin).await?;
    let renamed = AgentChanges {
        name: "  Novo Nome ".to_owned(),
        root: "/srv/web".to_owned(),
        ..changes(&agent)
    };

    app.put(agent_url(&workspace, &agent))
        .acting_as(&plain)
        .json(edit_body(&renamed))
        .await
        .assert_forbidden();
    assert_eq!(reloaded(&agent).await?.name, agent.name);

    app.put(agent_url(&workspace, &agent))
        .acting_as(&admin)
        .json(edit_body(&renamed))
        .await
        .assert_redirect_to(agent_url(&workspace, &agent));

    let edited = reloaded(&agent).await?;
    assert_eq!((edited.name.as_str(), edited.root.as_str()), ("novo-nome", "/srv/web"));

    Ok(())
}

#[laravel::test]
async fn editing_an_agent_of_another_workspace_is_404(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        ..
    } = setup().await?;
    let other = db::transaction(async |tx| create_workspace(tx, &owner, "Outra").await).await?;
    let foreign = agent_in(&other, &grant_in(&device, &other, &["/srv/api"]).await?).await?;

    app.put(agent_url(&workspace, &foreign))
        .acting_as(&owner)
        .json(edit_body(&AgentChanges {
            name: "invasor".to_owned(),
            ..changes(&foreign)
        }))
        .await
        .assert_status(404);
    assert_ne!(reloaded(&foreign).await?.name, "invasor");

    Ok(())
}

#[laravel::test]
async fn a_root_outside_the_grant_a_repeated_name_or_kit_and_a_bad_model_are_refused(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        grant,
    } = setup().await?;
    let member = member_row(&workspace, &owner).await?;
    let first = create_agent(&owner, &member, new_agent(&grant, "revisor", first_kit()))
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let second = create_agent(&owner, &member, new_agent(&grant, "tester", second_kit()))
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    let other_grant = grant_in(&device, &workspace, &["/outra"]).await?;
    assert!(other_grant.id != grant.id);

    for refused in ["/outra", "/outra/x", "/srv", "/srv/apis", "relativa", "/srv/api/../web"] {
        let input = AgentChanges {
            root: refused.to_owned(),
            ..changes(&first)
        };
        assert_eq!(
            edit_refusal(&first, input).await,
            "A raiz precisa ficar dentro de uma pasta do DeviceGrant.",
            "{refused:?}"
        );
    }
    let taken_name = AgentChanges {
        name: " TESTER ".to_owned(),
        ..changes(&first)
    };
    assert_eq!(
        edit_refusal(&first, taken_name).await,
        "Já existe um Agent com este nome."
    );
    let taken_kit = AgentChanges {
        kit: second.kit(),
        ..changes(&first)
    };
    assert_eq!(
        edit_refusal(&first, taken_kit).await,
        "Já existe um Agent com este visual."
    );
    let bad_model = AgentChanges {
        model: Some("opus 4".to_owned()),
        ..changes(&first)
    };
    assert_eq!(
        edit_refusal(&first, bad_model).await,
        "Use letras, números, ponto, hífen, sublinhado e dois-pontos."
    );
    let bad_name = AgentChanges {
        name: "dois nomes!".to_owned(),
        ..changes(&first)
    };
    assert_eq!(edit_refusal(&first, bad_name).await, "Use letras, números e hífens.");

    app.put(agent_url(&workspace, &first))
        .acting_as(&owner)
        .json(edit_body(&AgentChanges {
            root: "/outra".to_owned(),
            ..changes(&first)
        }))
        .await
        .assert_invalid_messages(&[("root", "A raiz precisa ficar dentro de uma pasta do DeviceGrant.")]);
    app.put(agent_url(&workspace, &first))
        .acting_as(&owner)
        .json(edit_body(&AgentChanges {
            kit: second.kit(),
            ..changes(&first)
        }))
        .await
        .assert_invalid_messages(&[("kit", "Já existe um Agent com este visual.")]);
    app.put(agent_url(&workspace, &first))
        .acting_as(&owner)
        .json(edit_body(&AgentChanges {
            name: "tester".to_owned(),
            ..changes(&first)
        }))
        .await
        .assert_invalid_messages(&[("name", "Já existe um Agent com este nome.")]);
    let unchanged = reloaded(&first).await?;
    assert_eq!(
        (unchanged.name.as_str(), unchanged.root.as_str(), unchanged.kit()),
        ("revisor", "/srv/api", first_kit())
    );

    let kept = update_agent(&owner, &first, changes(&first))
        .await
        .map_err(|error| laravel::Error::msg(error.to_string()))?;
    assert_eq!(kept.name, "revisor");

    Ok(())
}

#[laravel::test]
async fn editing_the_name_works_with_the_device_offline_and_keeps_a_paused_agent_paused(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut agent = world.agent("revisor", "/r").await?;
    update!(agent {
        paused_at: laravel::now()
    })
    .await?;
    assert_eq!(world.device.state, DeviceState::Offline);

    app.put(agent_url(&world.workspace, &agent))
        .acting_as(&world.owner)
        .json(edit_body(&AgentChanges {
            name: "outro".to_owned(),
            ..changes(&agent)
        }))
        .await
        .assert_redirect_to(agent_url(&world.workspace, &agent));

    let edited = reloaded(&agent).await?;
    assert_eq!(edited.name, "outro");
    assert!(edited.is_paused());

    Ok(())
}

#[laravel::test]
async fn editing_tells_the_active_members_the_new_name_and_kit(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("revisor", "/r").await?;
    let kit = Kit {
        shape: AgentShape::Diamond,
        color: AgentColor::Lime,
        eyes: AgentEyes::Moon,
    };
    let events = event::fake();

    app.put(agent_url(&world.workspace, &agent))
        .acting_as(&world.owner)
        .json(edit_body(&AgentChanges {
            name: "Outro Nome".to_owned(),
            kit,
            ..changes(&agent)
        }))
        .await
        .assert_redirect_to(agent_url(&world.workspace, &agent));

    events.assert_dispatched_where::<AgentUpdated>(|event| {
        (event.agent_id, event.name.as_str(), event.kit, event.paused) == (agent.id, "outro-nome", kit, false)
            && event.recipient_user_ids.contains(&world.owner.id)
    });

    Ok(())
}

#[laravel::test]
async fn changing_the_model_keeps_the_native_session(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut daemon = connected_daemon(&world).await;
    let agent = agent_with_session(&world, &app, &mut daemon, "sessao-1").await?;

    app.put(agent_url(&world.workspace, &agent))
        .acting_as(&world.owner)
        .json(edit_body(&AgentChanges {
            model: Some("opus-4".to_owned()),
            ..changes(&agent)
        }))
        .await
        .assert_redirect_to(agent_url(&world.workspace, &agent));

    let session = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id))
        .first_or_fail()
        .await?;
    assert_eq!(session.native_session_id.as_deref(), Some("sessao-1"));
    world
        .say(&app, &world.general, "@revisor de novo")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart {
        native_session_id,
        model,
        ..
    }) = daemon.recv().await
    else {
        panic!("expected run.start");
    };
    assert_eq!(
        (native_session_id.as_deref(), model.as_deref()),
        (Some("sessao-1"), Some("opus-4"))
    );

    Ok(())
}

#[laravel::test]
async fn changing_the_root_clears_every_native_session_and_the_next_start_has_the_new_root(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut daemon = connected_daemon(&world).await;
    let agent = agent_with_session(&world, &app, &mut daemon, "sessao-1").await?;

    app.put(agent_url(&world.workspace, &agent))
        .acting_as(&world.owner)
        .json(edit_body(&AgentChanges {
            root: "/r/novo".to_owned(),
            ..changes(&agent)
        }))
        .await
        .assert_redirect_to(agent_url(&world.workspace, &agent));

    let sessions = AgentSession::query()
        .filter(AgentSession::agent_id.eq(agent.id))
        .get()
        .await?;
    assert!(!sessions.is_empty());
    assert!(sessions.iter().all(|session| session.native_session_id.is_none()));
    world
        .say(&app, &world.general, "@revisor de novo")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart {
        native_session_id,
        root,
        ..
    }) = daemon.recv().await
    else {
        panic!("expected run.start");
    };
    assert_eq!((native_session_id, root.as_str()), (None, "/r/novo"));

    Ok(())
}

#[laravel::test]
async fn a_late_start_of_a_run_in_the_old_root_does_not_bring_back_its_session(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let mut daemon = connected_daemon(&world).await;
    let agent = agent_with_session(&world, &app, &mut daemon, "sessao-1").await?;
    world
        .say(&app, &world.general, "@revisor de novo")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart { run_id, .. }) = daemon.recv().await else {
        panic!("expected run.start");
    };

    app.put(agent_url(&world.workspace, &agent))
        .acting_as(&world.owner)
        .json(edit_body(&AgentChanges {
            root: "/r/novo".to_owned(),
            ..changes(&agent)
        }))
        .await
        .assert_redirect_to(agent_url(&world.workspace, &agent));
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence: 1,
            event: RunEvent::Started {
                native_session_id: "sessao-antiga".to_owned(),
            },
        })
        .await;
    daemon
        .send(DaemonMessage::Event {
            run_id,
            sequence: 2,
            event: RunEvent::Finished {
                result: FinishResult::Completed,
                exit_code: Some(0),
                error: None,
                tokens: Tokens {
                    input: 1,
                    cache_write: 1,
                    cache_read: 1,
                    output: 1,
                },
                stderr: None,
            },
        })
        .await;
    assert_eq!(daemon.recv().await, Some(ServerMessage::Ack { run_id, sequence: 2 }));

    world
        .say(&app, &world.general, "@revisor e agora")
        .await
        .assert_status(201);
    let Some(ServerMessage::RunStart {
        native_session_id,
        root,
        ..
    }) = daemon.recv().await
    else {
        panic!("expected run.start");
    };
    assert_eq!((native_session_id, root.as_str()), (None, "/r/novo"));

    Ok(())
}

#[laravel::test]
async fn the_agent_page_gives_the_folders_of_the_grant_to_an_admin_and_nothing_to_a_member(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let agent = agent_in(&workspace, &grant).await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;

    app.get(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("edit.folders", json!(["/srv/api", "/srv/web"]));
    app.get(agent_url(&workspace, &agent))
        .acting_as(&plain)
        .await
        .assert_inertia()
        .equals("edit", json!(null));

    Ok(())
}

async fn grant_with_cap(workspace: &Workspace, device: &Device, cap: AutonomyLevel) -> laravel::Result<DeviceGrant> {
    let mut grant = grant_in(device, workspace, &["/srv/api", "/srv/web"]).await?;
    update!(grant { autonomy_cap: cap }).await?;

    Ok(grant)
}

fn body_with(grant: &DeviceGrant, name: &str, kit: &Kit, autonomy: Option<&str>) -> serde_json::Value {
    let mut body = body(grant, name, kit);
    if let Some(autonomy) = autonomy {
        body["autonomy"] = json!(autonomy);
    }

    body
}

#[laravel::test]
async fn creating_above_the_cap_is_refused_on_the_autonomy_field_and_without_a_level_it_follows_the_cap(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        ..
    } = setup().await?;
    let edits = grant_with_cap(&workspace, &device, AutonomyLevel::EditsAllowed).await?;
    let strict = grant_with_cap(&workspace, &device, AutonomyLevel::Supervised).await?;

    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body_with(&edits, "revisor", &first_kit(), Some("autonomous")))
        .await
        .assert_invalid_messages(&[("autonomy", "O teto do DeviceGrant é Edições permitidas.")]);
    assert!(agents_of(&workspace).await?.is_empty());

    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body_with(&strict, "revisor", &first_kit(), None))
        .await
        .assert_status(302);
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body_with(&edits, "tester", &second_kit(), Some("supervised")))
        .await
        .assert_status(302);

    let levels: Vec<_> = agents_of(&workspace)
        .await?
        .iter()
        .map(|agent| agent.autonomy)
        .collect();
    assert_eq!(levels, vec![AutonomyLevel::Supervised, AutonomyLevel::Supervised]);

    Ok(())
}

#[laravel::test]
async fn a_plain_member_cannot_store_any_level(app: Application) -> laravel::Result<()> {
    let Setup { workspace, device, .. } = setup().await?;
    let grant = grant_with_cap(&workspace, &device, AutonomyLevel::Autonomous).await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;

    for level in ["supervised", "edits_allowed", "autonomous"] {
        app.post(agents_url(&workspace))
            .acting_as(&plain)
            .json(body_with(&grant, "revisor", &first_kit(), Some(level)))
            .await
            .assert_forbidden();
        app.put(agent_url(&workspace, &agent_in(&workspace, &grant).await?))
            .acting_as(&plain)
            .json(json!({ "name": "x", "model": null, "kit": second_kit(), "root": "/srv/api", "autonomy": level }))
            .await
            .assert_forbidden();
    }
    assert!(
        agents_of(&workspace)
            .await?
            .iter()
            .all(|agent| agent.autonomy == AutonomyLevel::EditsAllowed)
    );

    Ok(())
}

#[laravel::test]
async fn editing_keeps_a_level_above_the_cap_but_raising_above_it_is_refused(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        ..
    } = setup().await?;
    let grant = grant_with_cap(&workspace, &device, AutonomyLevel::EditsAllowed).await?;
    let mut high = agent_in(&workspace, &grant).await?;
    update!(high {
        autonomy: AutonomyLevel::Autonomous
    })
    .await?;
    let mut low = agent_in(&workspace, &grant).await?;
    update!(low {
        autonomy: AutonomyLevel::Supervised
    })
    .await?;
    let edit = |agent: &Agent, name: &str, autonomy: &str| {
        app.put(agent_url(&workspace, agent)).acting_as(&owner).json(json!({
            "name": name, "model": null, "kit": agent.kit(), "root": "/srv/api", "autonomy": autonomy,
        }))
    };

    edit(&high, "renomeado", "autonomous")
        .await
        .assert_redirect_to(agent_url(&workspace, &high));
    let renamed = reloaded(&high).await?;
    assert_eq!(
        (renamed.name.as_str(), renamed.autonomy),
        ("renomeado", AutonomyLevel::Autonomous)
    );

    edit(&low, &low.name, "autonomous")
        .await
        .assert_invalid_messages(&[("autonomy", "O teto do DeviceGrant é Edições permitidas.")]);
    assert_eq!(reloaded(&low).await?.autonomy, AutonomyLevel::Supervised);

    edit(&low, &low.name, "edits_allowed")
        .await
        .assert_redirect_to(agent_url(&workspace, &low));
    assert_eq!(reloaded(&low).await?.autonomy, AutonomyLevel::EditsAllowed);

    Ok(())
}

#[laravel::test]
async fn the_show_props_carry_the_effective_level_with_the_cap_right_after_it_changes(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        device,
        ..
    } = setup().await?;
    let grant = grant_with_cap(&workspace, &device, AutonomyLevel::Autonomous).await?;
    let mut agent = agent_in(&workspace, &grant).await?;
    update!(agent {
        autonomy: AutonomyLevel::Autonomous
    })
    .await?;

    app.get(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("agent.autonomy", "autonomous")
        .equals("agent.effective", "autonomous")
        .equals("agent.autonomy_cap", "autonomous");

    app.put(format!(
        "/workspaces/{}/devices/{}/grants/{}",
        workspace.id, device.id, grant.id
    ))
    .acting_as(&owner)
    .json(json!({ "autonomy_cap": "supervised", "approvals_locked": true }))
    .await
    .assert_status(302);

    app.get(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .equals("agent.autonomy", "autonomous")
        .equals("agent.effective", "supervised")
        .equals("agent.autonomy_cap", "supervised");

    let form = app
        .get(format!("{}/create", agents_url(&workspace)))
        .acting_as(&owner)
        .await
        .json();
    let listed = form["grants"]
        .as_array()
        .expect("grants")
        .iter()
        .find(|row| row["id"] == json!(grant.id));
    assert_eq!(listed.map(|row| &row["autonomy_cap"]), Some(&json!("supervised")));

    Ok(())
}

async fn description_of(agent: &Agent) -> laravel::Result<Option<String>> {
    Ok(reloaded(agent).await?.description)
}

async fn audit_events_of(agent: &Agent) -> laravel::Result<Vec<AuditEvent>> {
    AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(AuditSubject::Agent) & AuditEvent::subject_id.eq(agent.id))
        .order_by(AuditEvent::id)
        .get()
        .await
}

#[laravel::test]
async fn creating_keeps_the_description_and_records_it_and_without_one_there_is_none(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let mut described = body(&grant, "revisor", &first_kit());
    described["description"] = json!("Revisa os PRs.");

    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(described)
        .await
        .assert_redirect();
    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(body(&grant, "tester", &second_kit()))
        .await
        .assert_redirect();

    let agents = agents_of(&workspace).await?;
    assert_eq!(
        agents
            .iter()
            .map(|agent| agent.description.as_deref())
            .collect::<Vec<_>>(),
        [Some("Revisa os PRs."), None]
    );
    let events = audit_events_of(&agents[0]).await?;
    let after = events[0].after.as_ref().map(|after| after.0["description"].clone());
    assert_eq!(after, Some(json!("Revisa os PRs.")));

    Ok(())
}

#[laravel::test]
async fn a_description_is_one_line_of_up_to_256_characters(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let with_description = |description: String| {
        let mut body = body(&grant, "revisor", &first_kit());
        body["description"] = json!(description);
        body
    };
    let refused = "A descrição tem 257 caracteres e o limite é 256.";

    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(with_description("é".repeat(257)))
        .await
        .assert_invalid_messages(&[("description", refused)]);
    assert!(agents_of(&workspace).await?.is_empty());

    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(with_description(format!("  {}\n ", "é".repeat(256))))
        .await
        .assert_redirect();
    let agent = agents_of(&workspace).await?.remove(0);
    assert_eq!(agent.description, Some("é".repeat(256)));

    let too_long = AgentChanges {
        description: Some("é".repeat(257)),
        ..changes(&agent)
    };
    app.put(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .json(edit_body(&too_long))
        .await
        .assert_invalid_messages(&[("description", refused)]);
    assert_eq!(description_of(&agent).await?, Some("é".repeat(256)));

    let lines = AgentChanges {
        description: Some(" Revisa\r\nos \t PRs.\0 ".to_owned()),
        ..changes(&agent)
    };
    app.put(agent_url(&workspace, &agent))
        .acting_as(&owner)
        .json(edit_body(&lines))
        .await
        .assert_redirect();
    assert_eq!(description_of(&agent).await?.as_deref(), Some("Revisa os PRs."));

    Ok(())
}

#[laravel::test]
async fn editing_only_the_description_writes_one_event_and_keeps_the_sessions(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut daemon = connected_daemon(&world).await;
    let agent = agent_with_session(&world, &app, &mut daemon, "sessao-1").await?;
    let session = || {
        AgentSession::query()
            .filter(AgentSession::agent_id.eq(agent.id))
            .first_or_fail()
    };
    let version = session().await?.version;
    let described = edit_body(&AgentChanges {
        description: Some("Revisa os PRs.".to_owned()),
        ..changes(&agent)
    });

    for _ in 0..2 {
        app.put(agent_url(&world.workspace, &agent))
            .acting_as(&world.owner)
            .json(described.clone())
            .await
            .assert_redirect_to(agent_url(&world.workspace, &agent));
    }

    assert_eq!(description_of(&agent).await?.as_deref(), Some("Revisa os PRs."));
    let events = audit_events_of(&agent).await?;
    assert_eq!(events.len(), 1);
    assert_eq!(
        (
            events[0].before.as_ref().map(|before| before.0.clone()),
            events[0].after.as_ref().map(|after| after.0.clone())
        ),
        (
            Some(json!({ "description": null })),
            Some(json!({ "description": "Revisa os PRs." }))
        )
    );
    let kept = session().await?;
    assert_eq!(
        (kept.native_session_id.as_deref(), kept.version),
        (Some("sessao-1"), version)
    );

    Ok(())
}

#[laravel::test]
async fn an_empty_or_absent_description_removes_it(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let mut agent = agent_in(&workspace, &grant).await?;
    update!(agent { root: "/srv/api" }).await?;
    let mut empty = edit_body(&changes(&agent));
    empty["description"] = json!("  ");
    let mut absent = edit_body(&changes(&agent));
    absent.as_object_mut().expect("an object").remove("description");

    for removal in [empty, absent] {
        update!(agent {
            description: "Revisa os PRs."
        })
        .await?;
        app.put(agent_url(&workspace, &agent))
            .acting_as(&owner)
            .json(removal)
            .await
            .assert_redirect();
        assert_eq!(description_of(&agent).await?, None);
    }

    Ok(())
}

#[laravel::test]
async fn a_plain_member_reads_the_description_and_cannot_change_it(app: Application) -> laravel::Result<()> {
    let Setup { workspace, grant, .. } = setup().await?;
    let mut agent = agent_in(&workspace, &grant).await?;
    update!(agent {
        description: "Revisa os PRs."
    })
    .await?;
    let (plain, _) = member_in(&workspace, MemberRole::Member).await?;

    app.get(agent_url(&workspace, &agent))
        .acting_as(&plain)
        .await
        .assert_inertia()
        .equals("agent.description", "Revisa os PRs.");
    app.put(agent_url(&workspace, &agent))
        .acting_as(&plain)
        .json(edit_body(&AgentChanges {
            description: Some("Outra.".to_owned()),
            ..changes(&agent)
        }))
        .await
        .assert_forbidden();
    assert_eq!(description_of(&agent).await?.as_deref(), Some("Revisa os PRs."));

    Ok(())
}

#[laravel::test]
async fn creating_with_instructions_starts_at_revision_1_and_without_them_at_0(
    app: Application,
) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let cases = [
        (
            "as-duas",
            AgentEyes::Grain,
            Some("Revisa os PRs."),
            Some("  Revise com calma.\n"),
        ),
        ("so-descricao", AgentEyes::Moon, Some("Revisa os PRs."), None),
        ("so-instrucoes", AgentEyes::Bean, None, Some("Revise com calma.")),
        ("nenhuma", AgentEyes::Pill, None, Some(" \n ")),
    ];

    for (name, eyes, description, instructions) in cases {
        let mut body = body(&grant, name, &kit(AgentShape::Square, AgentColor::Pink, eyes));
        body["description"] = json!(description);
        body["instructions"] = json!(instructions);
        app.post(agents_url(&workspace))
            .acting_as(&owner)
            .json(body)
            .await
            .assert_redirect();
    }

    let agents = agents_of(&workspace).await?;
    assert_eq!(
        agents
            .iter()
            .map(|agent| (
                agent.description.as_deref(),
                agent.instructions.as_deref(),
                agent.instructions_revision
            ))
            .collect::<Vec<_>>(),
        [
            (Some("Revisa os PRs."), Some("Revise com calma."), 1),
            (Some("Revisa os PRs."), None, 0),
            (None, Some("Revise com calma."), 1),
            (None, None, 0),
        ]
    );

    Ok(())
}

#[laravel::test]
async fn instructions_over_8192_bytes_refuse_the_agent(app: Application) -> laravel::Result<()> {
    let Setup {
        owner,
        workspace,
        grant,
        ..
    } = setup().await?;
    let mut over = body(&grant, "revisor", &first_kit());
    over["instructions"] = json!(format!("{}a", "é".repeat(4096)));

    app.post(agents_url(&workspace))
        .acting_as(&owner)
        .json(over)
        .await
        .assert_invalid_messages(&[(
            "instructions",
            "As instruções têm 8193 bytes e o limite é 8192. Nada foi gravado.",
        )]);

    assert!(agents_of(&workspace).await?.is_empty());

    Ok(())
}

#[laravel::test]
async fn the_database_refuses_an_unbound_agent_that_is_not_the_maestro(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let id = world.agent("revisor", "/r").await?.id;

    let refused = db::query!(
        "INSERT INTO agents (workspace_id, device_grant_id, name, cli, root, kit_shape, kit_color, kit_eyes,
                             created_at, updated_at)
         SELECT workspace_id, NULL, 'solto', cli, root, CASE WHEN kit_shape = 'wide' THEN 'tall' ELSE 'wide' END, kit_color, kit_eyes, now(), now()
         FROM agents WHERE id = {id}"
    )
    .update()
    .await;

    let error = refused.expect_err("an unbound Agent that is not the Maestro");
    assert!(error.to_string().contains("agents_unbound_only_maestro"), "{error}");

    Ok(())
}

#[laravel::test]
async fn the_database_refuses_a_second_maestro_in_a_workspace(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let id = world.agent("revisor", "/r").await?.id;

    let refused = db::query!(
        "INSERT INTO agents (workspace_id, device_grant_id, name, cli, root, kit_shape, kit_color, kit_eyes, is_maestro,
                             created_at, updated_at)
         SELECT workspace_id, NULL::bigint, 'maestro-a', cli, '', CASE WHEN kit_shape = 'wide' THEN 'tall' ELSE 'wide' END, kit_color, kit_eyes, true, now(), now()
         FROM agents WHERE id = {id}
         UNION ALL
         SELECT workspace_id, NULL::bigint, 'maestro-b', cli, '', CASE WHEN kit_shape = 'hexagon' THEN 'screen' ELSE 'hexagon' END, kit_color, kit_eyes, true, now(), now()
         FROM agents WHERE id = {id}"
    )
    .update()
    .await;

    let error = refused.expect_err("two Maestros in one Workspace");
    assert!(
        error.to_string().contains("agents_one_maestro_per_workspace"),
        "{error}"
    );

    Ok(())
}
