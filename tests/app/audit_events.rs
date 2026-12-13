use app::models::{AuditAction, AuditEvent, AuditSubject, User};
use laravel::db;
use laravel::model::create;
use laravel::testing::prelude::*;
use serde_json::json;

async fn an_event(user: &User) -> laravel::Result<AuditEvent> {
    create!(AuditEvent {
        workspace_id: None::<i64>,
        user_id: user.id,
        user_name: user.name.as_str(),
        subject_type: AuditSubject::Agent,
        subject_id: 7,
        subject_name: "Ana Agente",
        action: AuditAction::Created,
        before: None::<db::Json<serde_json::Value>>,
        after: None::<db::Json<serde_json::Value>>,
        created_at: laravel::now(),
    })
    .await
}

#[laravel::test]
async fn the_database_refuses_to_change_or_delete_an_audit_event(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let event = an_event(&user).await?;
    let id = event.id;

    let updated = db::transaction(async |_| {
        db::query!("UPDATE audit_events SET subject_name = 'Outro' WHERE id = {id}")
            .update()
            .await
    })
    .await;
    let deleted =
        db::transaction(async |_| db::query!("DELETE FROM audit_events WHERE id = {id}").delete().await).await;

    assert!(updated.is_err(), "an UPDATE must be refused");
    assert!(deleted.is_err(), "a DELETE must be refused");
    app.assert_database_has(
        "audit_events",
        json!({ "id": id, "subject_name": "Ana Agente", "action": "created" }),
    )
    .await;

    Ok(())
}

use app::actions::invitations::revoke_invitation;
use app::actions::mcp_servers;
use app::actions::members::remove_member;
use app::models::{
    Agent, AgentSecret, AutonomyLevel, Device, DeviceGrant, DeviceState, Invitation, McpServer, Member, MemberRole,
    Message, Routine,
};
use app::models::{AgentColor, AgentEyes, AgentMcpServer, AgentShape, BudgetWindow, Kit};
use laravel::db::Json;
use laravel::model::update;
use regents_protocol::inventory::{CliInventory, Inventory};
use serde_json::Value;
use support::world::{World, world};

use crate::support;

async fn all_of(kind: AuditSubject) -> laravel::Result<Vec<AuditEvent>> {
    AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(kind))
        .order_by(AuditEvent::id)
        .get()
        .await
}

async fn of(kind: AuditSubject, id: i64) -> laravel::Result<Vec<AuditEvent>> {
    Ok(all_of(kind)
        .await?
        .into_iter()
        .filter(|event| event.subject_id == id)
        .collect())
}

async fn only(kind: AuditSubject, id: i64) -> laravel::Result<AuditEvent> {
    let mut events = of(kind, id).await?;
    assert_eq!(events.len(), 1, "one {kind:?} event expected for {id}");

    Ok(events.remove(0))
}

fn before(event: &AuditEvent) -> Option<Value> {
    event.before.as_ref().map(|json| json.0.clone())
}

fn after(event: &AuditEvent) -> Option<Value> {
    event.after.as_ref().map(|json| json.0.clone())
}

fn state(value: impl serde::Serialize) -> Value {
    serde_json::to_value(value).expect("a serializable value")
}

fn inventory_with_claude() -> Inventory {
    Inventory {
        claude: CliInventory {
            installed: true,
            version: Some("2.0.1".to_owned()),
            logged_in: true,
        },
        ..Default::default()
    }
}

async fn device_with_roots(user: &app::models::User, roots: &[&str]) -> laravel::Result<Device> {
    Device::factory()
        .for_(Device::user, user)
        .online()
        .with_roots(roots)
        .create()
        .await
}

async fn member_row(world: &World, user: &app::models::User) -> laravel::Result<Member> {
    Member::query()
        .filter(Member::workspace_id.eq(world.workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await
}

fn agent_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id)
}

#[laravel::test]
async fn editing_an_agent_writes_one_event_with_only_the_fields_that_changed(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    let autonomy = if agent.autonomy == AutonomyLevel::Supervised {
        AutonomyLevel::EditsAllowed
    } else {
        AutonomyLevel::Supervised
    };

    app.put(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "name": "ana-web", "root": "/r", "model": "", "kit": agent.kit(), "autonomy": autonomy }))
        .await;

    let event = only(AuditSubject::Agent, agent.id).await?;
    assert_eq!(event.action, AuditAction::Updated);
    assert_eq!(event.user_id, Some(world.owner.id));
    assert_eq!(event.user_name, "Ana");
    assert_eq!(event.workspace_id, Some(world.workspace.id));
    assert_eq!(event.subject_name, "ana-web");
    assert_eq!(
        before(&event),
        Some(json!({ "name": "ana-api", "autonomy": state(agent.autonomy) }))
    );
    assert_eq!(
        after(&event),
        Some(json!({ "name": "ana-web", "autonomy": state(autonomy) }))
    );

    Ok(())
}

#[laravel::test]
async fn creating_an_agent_writes_its_state_in_the_same_request(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut device = device_with_roots(&world.owner, &["/srv"]).await?;
    update!(device {
        inventory: Json(inventory_with_claude()),
    })
    .await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/srv/api"])
        .create()
        .await?;

    app.post(format!("/workspaces/{}/agents", world.workspace.id))
        .acting_as(&world.owner)
        .json(json!({
            "name": "ana-novo",
            "description": "Revisa os PRs.",
            "instructions": "Revise com calma.",
            "device_grant_id": grant.id,
            "root": "/srv/api",
            "model": "",
            "kit": Kit { shape: AgentShape::Wide, color: AgentColor::Mint, eyes: AgentEyes::Moon },
            "invite_default": false,
        }))
        .await
        .assert_redirect();

    let created = AuditEvent::query()
        .filter(AuditEvent::subject_type.eq(AuditSubject::Agent))
        .filter(AuditEvent::subject_name.ne("maestro"))
        .first_or_fail()
        .await?;
    assert_eq!(created.action, AuditAction::Created);
    assert_eq!(created.subject_name, "ana-novo");
    assert_eq!(before(&created), None);
    let state = after(&created).expect("the state after the creation");
    assert_eq!(state["name"], "ana-novo");
    assert_eq!(state["description"], "Revisa os PRs.");
    assert_eq!(state["instructions"], "Revise com calma.");
    assert!(created.via.is_none(), "a change of the screen comes through no Agent");

    Ok(())
}

#[laravel::test]
async fn saving_an_agent_without_a_change_writes_no_event(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    let body = json!({ "name": "ana-web", "root": "/r", "model": "", "kit": agent.kit(), "autonomy": agent.autonomy });

    app.put(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .json(body.clone())
        .await;
    assert_eq!(
        of(AuditSubject::Agent, agent.id).await?.len(),
        1,
        "the control edit must write its event"
    );

    app.put(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .json(body)
        .await;
    assert_eq!(
        of(AuditSubject::Agent, agent.id).await?.len(),
        1,
        "the save without a change adds nothing"
    );

    Ok(())
}

#[laravel::test]
async fn a_refused_agent_edit_writes_no_event(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;

    app.put(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "name": "ana-web", "root": "/r", "model": "", "kit": agent.kit(), "autonomy": agent.autonomy }))
        .await;
    assert_eq!(
        of(AuditSubject::Agent, agent.id).await?.len(),
        1,
        "the control edit must write its event"
    );

    app.put(agent_url(&world, &agent))
        .acting_as(&world.owner)
        .json(json!({ "name": "ana-x", "root": "/fora", "model": "", "kit": agent.kit(), "autonomy": agent.autonomy }))
        .await;

    assert_eq!(Agent::find_or_fail(agent.id).await?.name, "ana-web");
    assert_eq!(
        of(AuditSubject::Agent, agent.id).await?.len(),
        1,
        "the refused edit adds nothing"
    );

    Ok(())
}

#[laravel::test]
async fn an_agent_budget_writes_the_ceiling_before_and_after(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    let body = json!({ "budget_tokens": 50_000, "budget_window": "daily" });

    app.put(format!("{}/budget", agent_url(&world, &agent)))
        .acting_as(&world.owner)
        .json(body.clone())
        .await;
    app.put(format!("{}/budget", agent_url(&world, &agent)))
        .acting_as(&world.owner)
        .json(body)
        .await;

    let event = only(AuditSubject::AgentBudget, agent.id).await?;
    assert_eq!(event.action, AuditAction::Updated);
    assert_eq!(
        before(&event),
        Some(json!({ "budget_tokens": null, "budget_window": null }))
    );
    assert_eq!(
        after(&event),
        Some(json!({ "budget_tokens": 50_000, "budget_window": state(BudgetWindow::Daily) }))
    );

    Ok(())
}

#[laravel::test]
async fn a_secret_writes_its_name_and_never_its_value(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    let secrets = format!("{}/secrets", agent_url(&world, &agent));

    app.post(&secrets)
        .acting_as(&world.owner)
        .form([("name", "VAULT_TOKEN"), ("value", "demo-tok-AMORA-93")])
        .await;
    app.post(&secrets)
        .acting_as(&world.owner)
        .form([("name", "VAULT_TOKEN"), ("value", "demo-tok-AMORA-94")])
        .await;
    let secret = AgentSecret::query().first_or_fail().await?;
    app.delete(format!("{secrets}/{}", secret.id))
        .acting_as(&world.owner)
        .await;

    let events = all_of(AuditSubject::AgentSecret).await?;
    let actions: Vec<AuditAction> = events.iter().map(|event| event.action).collect();
    assert_eq!(
        actions,
        [AuditAction::Created, AuditAction::ValueChanged, AuditAction::Removed]
    );
    assert_eq!(before(&events[2]), Some(json!({ "name": "VAULT_TOKEN" })));
    assert_eq!(after(&events[0]), Some(json!({ "name": "VAULT_TOKEN" })));
    for event in &events {
        assert_eq!(event.subject_name, "VAULT_TOKEN");
        assert!(!serde_json::to_string(&event.before)?.contains("demo-tok"));
        assert!(!serde_json::to_string(&event.after)?.contains("demo-tok"));
    }

    Ok(())
}

#[laravel::test]
async fn the_tools_of_an_agent_write_the_servers_and_the_device_servers_it_enables(
    app: Application,
) -> laravel::Result<()> {
    let _http = mcp_remote();
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    add_server(&app, &world).await;
    let server = McpServer::query().first_or_fail().await?;

    app.put(format!("{}/tools", agent_url(&world, &agent)))
        .acting_as(&world.owner)
        .json(json!({
            "servers": [{ "id": server.id, "restrictions": [{ "tool": "get_issue", "risk": "blocked" }] }],
            "device_mcp": ["figma"],
        }))
        .await;

    let event = only(AuditSubject::Agent, agent.id).await?;
    assert_eq!(event.action, AuditAction::Updated);
    assert_eq!(before(&event), Some(json!({ "mcp_servers": {}, "device_mcp": [] })));
    assert_eq!(
        after(&event),
        Some(json!({ "mcp_servers": { "github": { "get_issue": "blocked" } }, "device_mcp": ["figma"] }))
    );
    assert!(AgentMcpServer::query().exists().await?);

    Ok(())
}

fn mcp_remote() -> laravel::http::client::HttpFake {
    use laravel::http::client::{self, Request};

    client::fake().with("mcp.test/*", |request: &Request| {
        let body = request.data();
        let result = json!({ "tools": [{ "name": "get_issue", "annotations": { "readOnlyHint": true } }] });

        client::response().json(json!({ "jsonrpc": "2.0", "id": body["id"], "result": result }))
    })
}

async fn add_server(app: &Application, world: &World) {
    app.post(format!("/workspaces/{}/mcp-servers", world.workspace.id))
        .acting_as(&world.owner)
        .json(json!({ "name": "github", "url": "https://mcp.test/mcp", "credential": "ghp-credencial" }))
        .await;
}

#[laravel::test]
async fn an_mcp_server_writes_its_creation_its_credential_its_tool_risk_and_its_removal(
    app: Application,
) -> laravel::Result<()> {
    let _http = mcp_remote();
    let world = world().await?;
    add_server(&app, &world).await;
    let server = McpServer::query().first_or_fail().await?;
    let url = format!("/workspaces/{}/mcp-servers/{}", world.workspace.id, server.id);

    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({ "credential": "ghp-novo" }))
        .await;
    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({ "credential": "ghp-novo" }))
        .await;
    app.put(format!("{url}/tool"))
        .acting_as(&world.owner)
        .json(json!({ "tool": "get_issue", "risk": "blocked" }))
        .await;
    app.delete(&url).acting_as(&world.owner).await;

    let events = of(AuditSubject::McpServer, server.id).await?;
    let actions: Vec<AuditAction> = events.iter().map(|event| event.action).collect();
    assert_eq!(
        actions,
        [
            AuditAction::Created,
            AuditAction::CredentialChanged,
            AuditAction::RiskChanged,
            AuditAction::Removed,
        ]
    );
    assert_eq!(
        after(&events[0]),
        Some(json!({ "name": "github", "url": "https://mcp.test/mcp", "credential": true }))
    );
    assert_eq!(before(&events[2]), Some(json!({ "tool": "get_issue", "risk": null })));
    assert_eq!(
        after(&events[2]),
        Some(json!({ "tool": "get_issue", "risk": "blocked" }))
    );
    assert_eq!(
        before(&events[3]),
        Some(json!({ "name": "github", "url": "https://mcp.test/mcp", "credential": true }))
    );
    assert!(!serde_json::to_string(&events)?.contains("ghp-"));

    Ok(())
}

#[laravel::test]
async fn a_device_grant_writes_its_creation_its_change_and_its_revocation(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let device = device_with_roots(&world.owner, &["/r"]).await?;
    let grants = format!("/workspaces/{}/devices/{}/grants", world.workspace.id, device.id);

    app.post(&grants)
        .acting_as(&world.owner)
        .json(json!({ "folders": ["/r"], "autonomy_cap": "supervised", "approvals_locked": true }))
        .await;
    let grant = DeviceGrant::query()
        .filter(DeviceGrant::device_id.eq(device.id))
        .first_or_fail()
        .await?;
    let url = format!("{grants}/{}", grant.id);
    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({ "autonomy_cap": "autonomous", "approvals_locked": false }))
        .await;
    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({ "autonomy_cap": "autonomous", "approvals_locked": false }))
        .await;
    app.delete(&url).acting_as(&world.owner).await;

    let events = of(AuditSubject::DeviceGrant, grant.id).await?;
    let actions: Vec<AuditAction> = events.iter().map(|event| event.action).collect();
    assert_eq!(
        actions,
        [AuditAction::Created, AuditAction::Updated, AuditAction::Revoked]
    );
    assert_eq!(events[0].subject_name, device.name);
    assert_eq!(
        after(&events[0]),
        Some(
            json!({ "folders": ["/r"], "autonomy_cap": "supervised", "approvals_locked": true, "run_cap": null, "revoked": false })
        )
    );
    assert_eq!(
        before(&events[1]),
        Some(json!({ "autonomy_cap": "supervised", "approvals_locked": true }))
    );
    assert_eq!(
        after(&events[1]),
        Some(json!({ "autonomy_cap": "autonomous", "approvals_locked": false }))
    );
    assert_eq!(before(&events[2]), Some(json!({ "revoked": false })));
    assert_eq!(after(&events[2]), Some(json!({ "revoked": true })));

    Ok(())
}

#[laravel::test]
async fn a_device_grant_budget_writes_the_ceiling_before_and_after(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let grant = world.grant.clone();
    let device = Device::find_or_fail(grant.device_id).await?;

    app.put(format!(
        "/workspaces/{}/devices/{}/grants/{}/budget",
        world.workspace.id, device.id, grant.id
    ))
    .acting_as(&world.owner)
    .json(json!({ "budget_tokens": 9_000, "budget_window": "weekly" }))
    .await;

    let event = only(AuditSubject::DeviceGrantBudget, grant.id).await?;
    assert_eq!(
        before(&event),
        Some(json!({ "budget_tokens": null, "budget_window": null }))
    );
    assert_eq!(
        after(&event),
        Some(json!({ "budget_tokens": 9_000, "budget_window": state(BudgetWindow::Weekly) }))
    );

    Ok(())
}

#[laravel::test]
async fn pairing_a_device_writes_an_event_without_a_workspace(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let started = start_pairing(&app, "mac-da-bia").await;

    app.post(format!("/devices/pair/{}", started.user_code))
        .acting_as(&world.owner)
        .await;

    let device = Device::query()
        .filter(Device::name.eq("mac-da-bia"))
        .first_or_fail()
        .await?;
    let event = only(AuditSubject::Device, device.id).await?;
    assert_eq!(event.action, AuditAction::Paired);
    assert_eq!(event.workspace_id, None);
    assert_eq!(event.subject_name, "mac-da-bia");
    assert_eq!(before(&event), None);
    assert_eq!(
        after(&event).map(|after| after["name"].clone()),
        Some(json!("mac-da-bia"))
    );

    Ok(())
}

struct Started {
    user_code: String,
}

async fn start_pairing(app: &Application, hostname: &str) -> Started {
    let body = app
        .post("/api/device/pairings")
        .json(json!({ "hostname": hostname, "platform": "macos", "daemon_version": "0.1.0" }))
        .await
        .json();

    Started {
        user_code: body["user_code"].as_str().expect("a user code").to_owned(),
    }
}

#[laravel::test]
async fn revoking_a_device_writes_each_grant_and_one_device_event_per_workspace(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let device = device_with_roots(&world.owner, &["/r"]).await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/r"])
        .create()
        .await?;

    app.delete(format!("/workspaces/{}/devices/{}", world.workspace.id, device.id))
        .acting_as(&world.owner)
        .await;

    let grant_event = only(AuditSubject::DeviceGrant, grant.id).await?;
    assert_eq!(grant_event.action, AuditAction::Revoked);
    let device_events = of(AuditSubject::Device, device.id).await?;
    assert_eq!(device_events.len(), 1);
    let event = &device_events[0];
    assert_eq!(event.action, AuditAction::Revoked);
    assert_eq!(event.workspace_id, Some(world.workspace.id));
    assert_eq!(before(event), Some(json!({ "state": state(DeviceState::Online) })));
    assert_eq!(after(event), Some(json!({ "state": state(DeviceState::Revoked) })));

    Ok(())
}

#[laravel::test]
async fn renaming_a_device_writes_its_name_before_and_after(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let device = device_with_roots(&world.owner, &["/r"]).await?;
    DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .create()
        .await?;
    let old_name = device.name.clone();

    app.put(format!("/workspaces/{}/devices/{}", world.workspace.id, device.id))
        .acting_as(&world.owner)
        .form([("name", "Mac do escritório")])
        .await;

    let event = only(AuditSubject::Device, device.id).await?;
    assert_eq!(event.action, AuditAction::Updated);
    assert_eq!(event.workspace_id, Some(world.workspace.id));
    assert_eq!(before(&event), Some(json!({ "name": old_name })));
    assert_eq!(after(&event), Some(json!({ "name": "Mac do escritório" })));

    Ok(())
}

#[laravel::test]
async fn a_routine_writes_its_creation_edit_pause_resume_and_removal(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    let routines = format!("/workspaces/{}/routines", world.workspace.id);

    app.post(&routines)
        .acting_as(&world.owner)
        .json(json!({
            "name": "Resumo",
            "instruction": "Resuma o canal",
            "agent_id": agent.id,
            "channel_id": world.general.id,
            "cron": "0 9 * * *",
        }))
        .await;
    let routine = Routine::query().first_or_fail().await?;
    let url = format!("{routines}/{}", routine.id);
    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({
            "name": "Resumo",
            "instruction": "Resuma o canal",
            "agent_id": agent.id,
            "channel_id": world.general.id,
            "cron": "0 10 * * *",
        }))
        .await;
    app.post(format!("{url}/pause")).acting_as(&world.owner).await;
    app.delete(format!("{url}/pause")).acting_as(&world.owner).await;
    app.delete(&url).acting_as(&world.owner).await;

    let events = of(AuditSubject::Routine, routine.id).await?;
    let actions: Vec<AuditAction> = events.iter().map(|event| event.action).collect();
    assert_eq!(
        actions,
        [
            AuditAction::Created,
            AuditAction::Updated,
            AuditAction::Paused,
            AuditAction::Resumed,
            AuditAction::Removed,
        ]
    );
    assert_eq!(
        after(&events[0]).map(|after| after["cron"].clone()),
        Some(json!("0 9 * * *"))
    );
    assert_eq!(before(&events[1]), Some(json!({ "cron": "0 9 * * *" })));
    assert_eq!(after(&events[1]), Some(json!({ "cron": "0 10 * * *" })));
    assert_eq!(
        after(&events[2]).map(|after| after["paused"].clone()),
        Some(json!(true))
    );
    assert_eq!(
        after(&events[3]).map(|after| after["paused"].clone()),
        Some(json!(false))
    );
    assert_eq!(
        before(&events[4]).map(|before| before["name"].clone()),
        Some(json!("Resumo"))
    );

    Ok(())
}

#[laravel::test]
async fn a_member_role_change_and_removal_write_before_and_after(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (user, _) = world.other_members().await?;
    let member = member_row(&world, &user).await?;
    let url = format!("/workspaces/{}/members/{}", world.workspace.id, member.id);

    app.put(&url)
        .acting_as(&world.owner)
        .json(json!({ "role": MemberRole::Admin }))
        .await;
    app.delete(&url).acting_as(&world.owner).await;

    let events = of(AuditSubject::Member, member.id).await?;
    assert_eq!(events.len(), 2);
    assert_eq!(events[0].action, AuditAction::Updated);
    assert_eq!(events[0].subject_name, user.name);
    assert_eq!(before(&events[0]), Some(json!({ "role": state(MemberRole::Member) })));
    assert_eq!(after(&events[0]), Some(json!({ "role": state(MemberRole::Admin) })));
    assert_eq!(events[1].action, AuditAction::Removed);
    assert_eq!(before(&events[1]), Some(json!({ "removed": false })));
    assert_eq!(after(&events[1]), Some(json!({ "removed": true })));

    Ok(())
}

#[laravel::test]
async fn an_invitation_writes_its_creation_and_its_revocation(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let invitations = format!("/workspaces/{}/invitations", world.workspace.id);

    app.post(&invitations)
        .acting_as(&world.owner)
        .json(json!({ "role": "member" }))
        .await;
    let invitation = Invitation::query().first_or_fail().await?;
    app.delete(format!("{invitations}/{}", invitation.id))
        .acting_as(&world.owner)
        .await;

    let events = of(AuditSubject::Invitation, invitation.id).await?;
    let actions: Vec<AuditAction> = events.iter().map(|event| event.action).collect();
    assert_eq!(actions, [AuditAction::Created, AuditAction::Revoked]);
    assert_eq!(after(&events[0]), Some(json!({ "role": "member", "revoked": false })));
    assert_eq!(before(&events[1]), Some(json!({ "revoked": false })));
    assert_eq!(after(&events[1]), Some(json!({ "revoked": true })));

    Ok(())
}

#[laravel::test]
async fn an_owner_deleting_a_message_of_another_member_writes_a_removal_and_no_text(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let (inside, _) = world.other_members().await?;
    let general = world.general.clone();
    world
        .say_as(&app, &inside, &general, "segredo do colega", laravel::str::uuid())
        .await;
    world.say(&app, &general, "minha própria mensagem").await;
    let theirs = Message::query()
        .filter(Message::body.eq("segredo do colega"))
        .first_or_fail()
        .await?;
    let own = Message::query()
        .filter(Message::body.eq("minha própria mensagem"))
        .first_or_fail()
        .await?;

    app.delete(format!("{}/messages/{}", world.channel_url(&general), theirs.id))
        .acting_as(&world.owner)
        .await;
    app.delete(format!("{}/messages/{}", world.channel_url(&general), own.id))
        .acting_as(&world.owner)
        .await;

    let events = all_of(AuditSubject::Message).await?;
    assert_eq!(events.len(), 1, "deleting your own message is not moderation");
    let event = &events[0];
    assert_eq!(event.subject_id, theirs.id);
    assert_eq!(event.action, AuditAction::Removed);
    assert_eq!(event.workspace_id, Some(world.workspace.id));
    let before = before(event).expect("where and when the Message was");
    assert_eq!(before["channel"], json!(general.name));
    assert_eq!(before["sent_at"], json!(theirs.created_at));
    assert_eq!(after(event), None);
    assert!(!serde_json::to_string(&events)?.contains("segredo do colega"));

    Ok(())
}

/// Two requests that read the row before either wrote it: only the first one changes it and is recorded.
#[laravel::test]
async fn the_same_removal_sent_twice_writes_one_event(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let (user, _) = world.other_members().await?;
    let member = member_row(&world, &user).await?;
    app.post(format!("/workspaces/{}/invitations", world.workspace.id))
        .acting_as(&world.owner)
        .json(json!({ "role": "member" }))
        .await;
    let invitation = Invitation::query().first_or_fail().await?;
    add_server(&app, &world).await;
    let server = McpServer::query().first_or_fail().await?;

    for _ in 0..2 {
        remove_member(&world.owner, &member).await.expect("the Member leaves");
        revoke_invitation(&world.owner, invitation.clone()).await?;
        mcp_servers::remove(&world.owner, &server).await?;
    }

    assert_eq!(of(AuditSubject::Member, member.id).await?.len(), 1);
    assert_eq!(
        of(AuditSubject::Invitation, invitation.id).await?.len(),
        2,
        "created and revoked"
    );
    assert_eq!(
        of(AuditSubject::McpServer, server.id).await?.len(),
        2,
        "created and removed"
    );

    Ok(())
}
