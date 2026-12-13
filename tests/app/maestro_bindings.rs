use crate::support;

use app::models::{
    Agent, AgentSession, AuditAction, AuditEvent, AuditSubject, AutonomyLevel, Device, DeviceGrant, DeviceState,
    MemberRole, Message, Run, RunStatus, User,
};
use laravel::db::Json;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use regents_protocol::inventory::{CliInventory, Inventory};
use serde_json::json;
use support::world::{World, runs_of, world};

const UNBOUND: &str = "Um Owner ou Admin precisa ligar o maestro a um Device.";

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

/// The `Device` of the `World` online, with `claude` ready.
async fn ready(world: &World) -> laravel::Result<Device> {
    let mut device = Device::find_or_fail(world.device.id).await?;
    update!(device {
        state: DeviceState::Online,
        inventory: Json(inventory(true, true)),
    })
    .await?;

    Ok(device)
}

fn binding_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}/binding", world.workspace.id, agent.id)
}

fn page_url(world: &World, agent: &Agent) -> String {
    format!("/workspaces/{}/agents/{}", world.workspace.id, agent.id)
}

fn binding(grant: &DeviceGrant, root: &str) -> serde_json::Value {
    json!({ "device_grant_id": grant.id, "root": root, "cli": "claude", "model": "" })
}

async fn member_of(world: &World, role: MemberRole) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    app::models::Member::factory()
        .for_(app::models::Member::workspace, &world.workspace)
        .for_(app::models::Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok(user)
}

async fn notices_in(world: &World) -> laravel::Result<Vec<String>> {
    Ok(Message::query()
        .filter(Message::channel_id.eq(world.general.id) & Message::member_id.is_null() & Message::agent_id.is_null())
        .order_by(Message::sequence)
        .get()
        .await?
        .into_iter()
        .map(|message| message.body)
        .collect())
}

/// Scenario 24: an offline `Device`, a CLI without login and a folder outside the `DeviceGrant` are refused on their
/// field; a good binding makes the next Mention queue a `Run`.
#[laravel::test]
async fn binding_checks_the_device_the_cli_and_the_folder_and_then_a_mention_runs(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let maestro = world.maestro().await?;
    let url = binding_url(&world, &maestro);

    app.put(&url)
        .acting_as(&world.owner)
        .json(binding(&world.grant, "/r"))
        .await
        .assert_invalid_messages(&[(
            "form",
            "O Device está offline. Inicie o daemon na máquina com regents-device service.",
        )]);
    let mut device = ready(&world).await?;
    update!(device {
        inventory: Json(inventory(true, false)),
    })
    .await?;
    app.put(&url)
        .acting_as(&world.owner)
        .json(binding(&world.grant, "/r"))
        .await
        .assert_invalid_messages(&[("cli", "Rode claude e faça login na máquina.")]);
    ready(&world).await?;
    app.put(&url)
        .acting_as(&world.owner)
        .json(binding(&world.grant, "/fora"))
        .await
        .assert_invalid_messages(&[("root", "A raiz precisa ficar dentro de uma pasta do DeviceGrant.")]);
    assert!(
        !Agent::find_or_fail(maestro.id).await?.is_bound(),
        "a refusal writes nothing"
    );

    app.put(&url)
        .acting_as(&world.owner)
        .json(binding(&world.grant, "/r/app"))
        .await
        .assert_redirect_to(page_url(&world, &maestro));
    let bound = Agent::find_or_fail(maestro.id).await?;
    assert_eq!(bound.device_grant_id, Some(world.grant.id));
    assert_eq!(bound.root, "/r/app");
    assert!(bound.paused_at.is_none());
    let event = AuditEvent::query()
        .filter(
            AuditEvent::subject_type.eq(AuditSubject::Agent)
                & AuditEvent::subject_id.eq(maestro.id)
                & AuditEvent::action.eq(AuditAction::Updated),
        )
        .first_or_fail()
        .await?;
    assert_eq!(event.user_id, Some(world.owner.id));

    world
        .say(&app, &world.general, "@maestro organize o board")
        .await
        .assert_status(201);
    assert_eq!(runs_of(&maestro).await?.len(), 1, "the Mention queues a Run");
    assert!(!notices_in(&world).await?.contains(&UNBOUND.to_owned()));

    Ok(())
}

/// Scenario 25: a new binding moves every `Session` to a new version, and a `Run` in progress ends where it started.
#[laravel::test]
async fn a_new_binding_renews_the_sessions_and_leaves_the_running_run_on_the_old_one(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    ready(&world).await?;
    let maestro = world.bind_maestro().await?;
    let session = create!(AgentSession {
        agent_id: maestro.id,
        channel_id: world.general.id,
        native_session_id: "sessao-1",
    })
    .await?;
    let running = Run::factory()
        .for_(Run::agent, &maestro)
        .for_(Run::channel, &world.general)
        .state(|run, _| run.status(RunStatus::Running).started_at(Some(laravel::now())))
        .create()
        .await?;
    let mut running = running;
    update!(running {
        device_grant_id: Some(world.grant.id),
    })
    .await?;
    let other = Device::factory()
        .for_(Device::user, &world.owner)
        .online()
        .create()
        .await?;
    let mut other = other;
    update!(other {
        inventory: Json(inventory(true, true)),
    })
    .await?;
    let new_grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &other)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/novo"])
        .create()
        .await?;

    app.put(binding_url(&world, &maestro))
        .acting_as(&world.owner)
        .json(binding(&new_grant, "/novo"))
        .await
        .assert_redirect();

    let renewed = AgentSession::find_or_fail(session.id).await?;
    assert_eq!(renewed.version, session.version + 1);
    assert!(renewed.reseed && renewed.native_session_id.is_none());
    let kept = Run::find_or_fail(running.id).await?;
    assert_eq!(kept.status, RunStatus::Running);
    let rebound = Agent::find_or_fail(maestro.id).await?;
    assert_eq!(rebound.device_grant_id, Some(new_grant.id));
    assert_eq!(
        kept.grant_id(&rebound),
        Some(world.grant.id),
        "the Run ends on the old binding"
    );

    app::actions::device_grants::revoke_grant(&world.owner, &world.grant).await?;
    assert_eq!(Run::find_or_fail(running.id).await?.status, RunStatus::Stopped);
    let still = Agent::find_or_fail(maestro.id).await?;
    assert_eq!(still.device_grant_id, Some(new_grant.id), "the new binding stays");

    Ok(())
}

/// Scenario 28: a plain `Member` gets no button and a 403 on the route.
#[laravel::test]
async fn a_plain_member_cannot_bind_the_maestro(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    ready(&world).await?;
    let maestro = world.maestro().await?;
    let member = member_of(&world, MemberRole::Member).await?;

    app.get(page_url(&world, &maestro))
        .acting_as(&member)
        .await
        .assert_inertia()
        .equals("binding_grants", serde_json::Value::Null);
    app.put(binding_url(&world, &maestro))
        .acting_as(&member)
        .json(binding(&world.grant, "/r"))
        .await
        .assert_status(403);
    assert!(!Agent::find_or_fail(maestro.id).await?.is_bound());

    app.get(page_url(&world, &maestro))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("binding_grants", 1)
        .equals("binding_grants.0.id", world.grant.id);

    Ok(())
}

#[laravel::test]
async fn an_ordinary_agent_has_no_binding(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    ready(&world).await?;
    let agent = world.agent("nora", "/r").await?;

    app.get(page_url(&world, &agent))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("binding_grants", serde_json::Value::Null);
    app.put(binding_url(&world, &agent))
        .acting_as(&world.owner)
        .json(binding(&world.grant, "/r"))
        .await
        .assert_not_found();

    Ok(())
}

/// The `AutonomyLevel` above the limit of the new `DeviceGrant` goes down to it, and a notice says so.
#[laravel::test]
async fn binding_lowers_the_autonomy_to_the_limit_and_says_so(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    ready(&world).await?;
    let mut maestro = world.maestro().await?;
    update!(maestro {
        autonomy: AutonomyLevel::Autonomous,
    })
    .await?;
    let cap = AutonomyLevel::Supervised;
    let mut grant = DeviceGrant::find_or_fail(world.grant.id).await?;
    update!(grant { autonomy_cap: cap }).await?;

    let bound = app
        .put(binding_url(&world, &maestro))
        .acting_as(&world.owner)
        .json(binding(&world.grant, "/r"))
        .await;
    app.get(page_url(&world, &maestro))
        .acting_as(&world.owner)
        .with_cookies_from(&bound)
        .await
        .assert_inertia()
        .flash(
            "notice",
            format!(
                "O AutonomyLevel do maestro desceu para {} por causa do limite do DeviceGrant.",
                cap.label()
            )
            .as_str(),
        );
    assert_eq!(Agent::find_or_fail(maestro.id).await?.autonomy, cap);

    Ok(())
}

/// Scenario 25a: revoking the `DeviceGrant` of the `Maestro` unbinds it, never pauses it, renews its `Session`s and stops
/// its `Run`s; the next Mention shows the notice.
#[laravel::test]
async fn revoking_the_grant_unbinds_the_maestro_without_a_pause(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    ready(&world).await?;
    let maestro = world.bind_maestro().await?;
    let nora = world.agent("nora", "/r").await?;
    let session = create!(AgentSession {
        agent_id: maestro.id,
        channel_id: world.general.id,
        native_session_id: "sessao-1",
    })
    .await?;
    world.say(&app, &world.general, "@maestro oi").await.assert_status(201);
    let queued = runs_of(&maestro).await?.remove(0);

    app::actions::device_grants::revoke_grant(&world.owner, &world.grant).await?;

    let unbound = Agent::find_or_fail(maestro.id).await?;
    assert_eq!(unbound.device_grant_id, None);
    assert_eq!(unbound.root, "");
    assert!(unbound.paused_at.is_none(), "the Maestro is never paused");
    assert!(
        Agent::find_or_fail(nora.id).await?.paused_at.is_some(),
        "an ordinary Agent is paused"
    );
    assert_eq!(
        AgentSession::find_or_fail(session.id).await?.version,
        session.version + 1
    );
    assert_eq!(Run::find_or_fail(queued.id).await?.status, RunStatus::Stopped);
    let event = AuditEvent::query()
        .filter(
            AuditEvent::subject_type.eq(AuditSubject::Agent)
                & AuditEvent::subject_id.eq(maestro.id)
                & AuditEvent::action.eq(AuditAction::Updated),
        )
        .order_by(AuditEvent::id.desc())
        .first_or_fail()
        .await?;
    assert_eq!(
        event.user_id,
        Some(world.owner.id),
        "the revocation leaves a row on the Maestro"
    );

    world
        .say(&app, &world.general, "@maestro de novo")
        .await
        .assert_status(201);
    assert_eq!(runs_of(&maestro).await?.len(), 1, "no new Run");
    assert!(notices_in(&world).await?.contains(&UNBOUND.to_owned()));

    Ok(())
}

/// Scenario 25a, the other way: the `Member` who owns the `Device` leaves the `Workspace`.
#[laravel::test]
async fn the_device_owner_leaving_unbinds_the_maestro(_app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let admin = member_of(&world, MemberRole::Admin).await?;
    let device = Device::factory().for_(Device::user, &admin).online().create().await?;
    let grant = DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, &world.workspace)
        .with_folders(&["/a"])
        .create()
        .await?;
    let mut maestro = world.maestro().await?;
    update!(maestro {
        device_grant_id: Some(grant.id),
        root: "/a",
    })
    .await?;
    let member = app::models::Member::query()
        .filter(app::models::Member::user_id.eq(admin.id))
        .first_or_fail()
        .await?;

    app::actions::members::remove_member(&world.owner, &member)
        .await
        .expect("the Admin leaves");

    let unbound = Agent::find_or_fail(maestro.id).await?;
    assert_eq!(unbound.device_grant_id, None);
    assert!(unbound.paused_at.is_none());

    Ok(())
}
