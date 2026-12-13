use crate::support;

use app::actions::agents::store_secret;
use app::actions::channels::join_channel;
use app::actions::devices::revoke_device;
use app::actions::workspaces::create_workspace;
use app::models::{
    AuditAction, AuditEvent, AuditSubject, Channel, ChannelVisibility, Device, DeviceGrant, Invitation, Locale, Member,
    MemberRole, Message, Routine, User, Workspace,
};
use laravel::db;
use laravel::model::{create, update};
use laravel::testing::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};
use support::world::{World, world};

/// An `AuditEvent` written as the change writes it, at `at`, in the `workspace` (none for a `Device` with no grant).
async fn event(
    workspace: Option<i64>,
    actor: &User,
    subject: (AuditSubject, i64, &str),
    action: AuditAction,
    at: &str,
) -> laravel::Result<AuditEvent> {
    let (kind, id, name) = subject;
    create!(AuditEvent {
        workspace_id: workspace,
        user_id: actor.id,
        user_name: actor.name.as_str(),
        subject_type: kind,
        subject_id: id,
        subject_name: name,
        action: action,
        before: None::<db::Json<Value>>,
        after: Some(db::Json(json!({ "name": name }))),
        created_at: at.parse::<Timestamp>().expect("a valid instant"),
    })
    .await
}

async fn member_in(workspace: &Workspace, role: MemberRole) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    Member::factory()
        .for_(Member::workspace, workspace)
        .for_(Member::user, &user)
        .state(move |member, _| member.role(role))
        .create()
        .await?;

    Ok(user)
}

/// A `Device` of `owner` with a grant in the `workspace`, the way the owner pairs it.
async fn device_with_grant(owner: &User, workspace: &Workspace, name: &'static str) -> laravel::Result<Device> {
    let device = Device::factory()
        .for_(Device::user, owner)
        .state(move |device, _| device.name(name))
        .create()
        .await?;
    DeviceGrant::factory()
        .for_(DeviceGrant::device, &device)
        .for_(DeviceGrant::workspace, workspace)
        .with_folders(&["/e"])
        .create()
        .await?;

    Ok(device)
}

fn audit_url(world: &World) -> String {
    format!("/workspaces/{}/audit-events", world.workspace.id)
}

fn device_audit_url(world: &World, device: &Device) -> String {
    format!("/workspaces/{}/devices/{}/audit-events", world.workspace.id, device.id)
}

#[laravel::test]
async fn a_member_gets_403_and_an_admin_or_the_owner_reads_the_audit(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let member = member_in(&world.workspace, MemberRole::Member).await?;
    let admin = member_in(&world.workspace, MemberRole::Admin).await?;
    event(
        Some(world.workspace.id),
        &world.owner,
        (AuditSubject::Agent, 1, "nora"),
        AuditAction::Created,
        "2026-12-10T12:00:00Z",
    )
    .await?;

    // Row 0 is the `created` event of the `Maestro`, written with the workspace, so it is the newest.
    app.get(audit_url(&world)).acting_as(&member).await.assert_status(403);
    app.get(audit_url(&world))
        .acting_as(&admin)
        .await
        .assert_inertia()
        .has_count("audit.rows", 2)
        .equals("audit.rows.1.subject_name", "nora");
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 2);

    Ok(())
}

#[laravel::test]
async fn the_page_lists_the_newest_first_fifty_a_page(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut newest = 0;
    for minute in 0..51 {
        let at = format!("2026-12-10T10:{:02}:00Z", minute);
        newest = event(
            Some(world.workspace.id),
            &world.owner,
            (AuditSubject::Routine, minute, "rotina"),
            AuditAction::Updated,
            &at,
        )
        .await?
        .id;
    }

    // Row 0 is the `created` event of the `Maestro`, written with the workspace, so it is the newest.
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 50)
        .equals("audit.has_more", true)
        .equals("audit.rows.1.id", newest);
    app.get(format!("{}?page=2", audit_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 2)
        .equals("audit.has_more", false);

    Ok(())
}

#[laravel::test]
async fn the_filters_keep_the_type_the_author_and_the_period(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let bia = member_in(&world.workspace, MemberRole::Admin).await?;
    event(
        Some(world.workspace.id),
        &world.owner,
        (AuditSubject::Agent, 1, "nora"),
        AuditAction::Updated,
        "2026-12-01T12:00:00Z",
    )
    .await?;
    let budget = event(
        Some(world.workspace.id),
        &bia,
        (AuditSubject::AgentBudget, 1, "nora"),
        AuditAction::Updated,
        "2026-12-05T12:00:00Z",
    )
    .await?;
    event(
        Some(world.workspace.id),
        &bia,
        (AuditSubject::Routine, 2, "bom dia"),
        AuditAction::Paused,
        "2026-12-09T12:00:00Z",
    )
    .await?;

    app.get(format!("{}?subject=agent_budget", audit_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 1)
        .equals("audit.rows.0.id", budget.id);
    app.get(format!("{}?author={}", audit_url(&world), bia.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 2);
    app.get(format!("{}?after=2026-12-02&before=2026-12-06", audit_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 1)
        .equals("audit.rows.0.id", budget.id);

    Ok(())
}

#[laravel::test]
async fn the_period_reads_the_days_of_the_workspace_timezone(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut workspace = Workspace::find_or_fail(world.workspace.id).await?;
    update!(workspace {
        timezone: "America/Sao_Paulo".to_owned()
    })
    .await?;
    // 02:30 UTC on the 10th is 23:30 on the 9th in São Paulo.
    let late = event(
        Some(world.workspace.id),
        &world.owner,
        (AuditSubject::Agent, 1, "nora"),
        AuditAction::Updated,
        "2026-12-10T02:30:00Z",
    )
    .await?;

    app.get(format!("{}?before=2026-12-09", audit_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 1)
        .equals("audit.rows.0.id", late.id);
    app.get(format!("{}?after=2026-12-10", audit_url(&world)))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 1)
        .equals("audit.rows.0.subject_name", "maestro");

    Ok(())
}

#[laravel::test]
async fn the_page_lists_the_events_of_its_workspace_only(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let stranger = User::factory().state(|user, _| user.name("Caio")).create().await?;
    let other = db::transaction(async |tx| create_workspace(tx, &stranger, "Outra").await).await?;
    event(
        Some(other.id),
        &stranger,
        (AuditSubject::Agent, 9, "lia"),
        AuditAction::Created,
        "2026-12-10T12:00:00Z",
    )
    .await?;
    event(
        None,
        &world.owner,
        (AuditSubject::Device, world.device.id, "mac-da-ana"),
        AuditAction::Paired,
        "2026-12-10T11:00:00Z",
    )
    .await?;

    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has_count("audit.rows", 1)
        .equals("audit.rows.0.subject_name", "maestro");

    Ok(())
}

#[laravel::test]
async fn the_tab_of_a_device_shows_its_own_events_only_to_its_owner(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let ana = &world.owner;
    let mine = &world.device;
    let other = device_with_grant(ana, &world.workspace, "iphone-da-ana").await?;
    let grant = &world.grant;
    let other_grant = DeviceGrant::query()
        .filter(DeviceGrant::device_id.eq(other.id))
        .first_or_fail()
        .await?;
    event(
        Some(workspace),
        ana,
        (AuditSubject::Device, mine.id, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T10:00:00Z",
    )
    .await?;
    event(
        None,
        ana,
        (AuditSubject::Device, mine.id, "mac-da-ana"),
        AuditAction::Paired,
        "2026-12-10T09:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        ana,
        (AuditSubject::DeviceGrant, grant.id, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T10:01:00Z",
    )
    .await?;
    event(
        Some(workspace),
        ana,
        (AuditSubject::DeviceGrantBudget, grant.id, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T10:02:00Z",
    )
    .await?;
    event(
        Some(workspace),
        ana,
        (AuditSubject::Device, other.id, "iphone-da-ana"),
        AuditAction::Updated,
        "2026-12-10T10:03:00Z",
    )
    .await?;
    event(
        Some(workspace),
        ana,
        (AuditSubject::DeviceGrant, other_grant.id, "iphone-da-ana"),
        AuditAction::Updated,
        "2026-12-10T10:04:00Z",
    )
    .await?;
    event(
        Some(workspace),
        ana,
        (AuditSubject::Agent, 99, "nora"),
        AuditAction::Updated,
        "2026-12-10T10:05:00Z",
    )
    .await?;
    let admin = member_in(&world.workspace, MemberRole::Admin).await?;

    app.get(device_audit_url(&world, mine))
        .acting_as(ana)
        .await
        .assert_ok()
        .assert_json_count_at("rows", 4);
    app.get(device_audit_url(&world, mine))
        .acting_as(&admin)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn a_revoked_device_keeps_its_audit_tab_for_its_owner(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    revoke_device(&world.device).await?;
    let device = Device::find_or_fail(world.device.id).await?;

    app.get(device_audit_url(&world, &device))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_count_at("rows", 2);

    Ok(())
}

#[laravel::test]
async fn the_tab_of_a_device_of_another_user_is_not_found(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let stranger = User::factory().create().await?;
    let theirs = Device::factory().for_(Device::user, &stranger).create().await?;

    app.get(device_audit_url(&world, &world.device))
        .acting_as(&world.owner)
        .await
        .assert_ok();
    app.get(device_audit_url(&world, &theirs))
        .acting_as(&world.owner)
        .await
        .assert_not_found();

    Ok(())
}

#[laravel::test]
async fn the_agent_and_its_budget_link_to_the_agent_page(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let agent = world.agent("nora", "/r").await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Agent, agent.id, "nora"),
        AuditAction::Updated,
        "2026-12-10T10:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::AgentBudget, agent.id, "nora"),
        AuditAction::Updated,
        "2026-12-10T11:00:00Z",
    )
    .await?;
    let page = format!("/workspaces/{workspace}/agents/{}", agent.id);

    // Row 0 is the `created` event of the `Maestro`, written with the workspace, so it is the newest.
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.1.href", page.as_str())
        .equals("audit.rows.2.href", page.as_str());

    Ok(())
}

#[laravel::test]
async fn an_agent_secret_links_to_the_page_of_its_agent(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let agent = world.agent("nora", "/r").await?;
    store_secret(&world.owner, &agent, "VAULT_TOKEN", "valor-do-segredo").await?;
    let page = format!("/workspaces/{workspace}/agents/{}", agent.id);

    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.0.subject_type", "agent_secret")
        .equals("audit.rows.0.href", page.as_str());

    Ok(())
}

#[laravel::test]
async fn a_device_links_to_its_page_only_for_its_owner_and_its_grant_to_the_device(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let caio = User::factory().state(|user, _| user.name("Caio")).create().await?;
    let theirs = Device::factory()
        .for_(Device::user, &caio)
        .state(|device, _| device.name("notebook-do-caio"))
        .create()
        .await?;
    let mine = world.device.id;
    let page = format!("/workspaces/{workspace}/devices/{mine}");
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Device, mine, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T09:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Device, theirs.id, "notebook-do-caio"),
        AuditAction::Updated,
        "2026-12-10T10:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::DeviceGrant, world.grant.id, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T11:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::DeviceGrantBudget, world.grant.id, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T12:00:00Z",
    )
    .await?;

    // Row 0 is the `created` event of the `Maestro`, written with the workspace, so it is the newest.
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.1.href", page.as_str())
        .equals("audit.rows.2.href", page.as_str())
        .equals("audit.rows.3.href", Value::Null)
        .equals("audit.rows.4.href", page.as_str());
    app.get(device_audit_url(&world, &world.device))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("rows.0.href", page.as_str());

    Ok(())
}

#[laravel::test]
async fn a_member_and_an_invitation_link_to_their_pages_and_a_gone_subject_has_no_link(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let invitation = Invitation::factory()
        .for_(Invitation::workspace, &world.workspace)
        .for_(Invitation::created_by, &world.member)
        .create()
        .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Invitation, invitation.id, "member"),
        AuditAction::Created,
        "2026-12-10T09:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Routine, 999_999, "rotina-apagada"),
        AuditAction::Removed,
        "2026-12-10T10:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Member, world.member.id, "Bia"),
        AuditAction::Updated,
        "2026-12-10T11:00:00Z",
    )
    .await?;

    // Row 0 is the `created` event of the `Maestro`, written with the workspace, so it is the newest.
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.1.href", format!("/workspaces/{workspace}/members"))
        .equals("audit.rows.2.href", Value::Null)
        .equals("audit.rows.3.href", format!("/workspaces/{workspace}/invitations"));

    Ok(())
}

#[laravel::test]
async fn a_message_links_to_its_conversation_only_for_a_reader_of_it(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let private = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.visibility(ChannelVisibility::Private))
        .create()
        .await?;
    let open = Message::factory()
        .for_(Message::channel, &world.general)
        .for_(Message::member, &world.member)
        .state(|message, _| message.sequence(1).body("oi"))
        .create()
        .await?;
    let hidden = Message::factory()
        .for_(Message::channel, &private)
        .for_(Message::member, &world.member)
        .state(|message, _| message.sequence(1).body("segredo"))
        .create()
        .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Message, open.id, "Bia"),
        AuditAction::Removed,
        "2026-12-10T10:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Message, hidden.id, "Bia"),
        AuditAction::Removed,
        "2026-12-10T11:00:00Z",
    )
    .await?;
    let general = world.general.id;
    let open_page = format!(
        "/workspaces/{workspace}/channels/{general}?message={0}#message-{0}",
        open.id
    );

    // Row 0 is the `created` event of the `Maestro`, written with the workspace, so it is the newest.
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.1.href", Value::Null)
        .equals("audit.rows.2.href", open_page.as_str());

    Ok(())
}

#[laravel::test(app = app::testing::without_audit_links)]
async fn with_the_audit_links_flag_off_no_row_has_a_link(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let workspace = world.workspace.id;
    let agent = world.agent("nora", "/r").await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Agent, agent.id, "nora"),
        AuditAction::Updated,
        "2026-12-10T10:00:00Z",
    )
    .await?;
    event(
        Some(workspace),
        &world.owner,
        (AuditSubject::Device, world.device.id, "mac-da-ana"),
        AuditAction::Updated,
        "2026-12-10T11:00:00Z",
    )
    .await?;

    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .has("audit.rows.0.href")
        .equals("audit.rows.0.href", Value::Null)
        .equals("audit.rows.1.href", Value::Null);
    app.get(device_audit_url(&world, &world.device))
        .acting_as(&world.owner)
        .await
        .assert_ok()
        .assert_json_path("rows.0.href", Value::Null);

    Ok(())
}

#[laravel::test]
async fn the_conversation_fields_read_only_for_a_reader_of_the_conversation(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let admin = member_in(&world.workspace, MemberRole::Admin).await?;
    let agent = world.agent("nora", "/r").await?;
    let private = Channel::factory()
        .for_(Channel::workspace, &world.workspace)
        .state(|channel, _| channel.name("secreto").visibility(ChannelVisibility::Private))
        .create()
        .await?;
    db::transaction(async |tx| join_channel(tx, &world.member, &private).await).await?;
    world.enroll(&private, &agent).await?;
    let routines = format!("/workspaces/{}/routines", world.workspace.id);
    for (name, channel) in [("Pública", &world.general), ("Privada", &private)] {
        let draft = |instruction: &str| {
            json!({
                "name": name,
                "instruction": instruction,
                "agent_id": agent.id,
                "channel_id": channel.id,
                "cron": "0 9 * * *",
            })
        };
        app.post(&routines)
            .acting_as(&world.owner)
            .json(draft("texto um"))
            .await;
        let routine = Routine::query().order_by(Routine::id.desc()).first_or_fail().await?;
        let url = format!("{routines}/{}", routine.id);
        app.put(&url).acting_as(&world.owner).json(draft("texto dois")).await;
        app.delete(&url).acting_as(&world.owner).await;
    }

    let hidden = "regents:hidden";
    for (reader, texts) in [
        (&world.owner, ["texto um", "texto dois", "secreto", "Privada"]),
        (&admin, [hidden; 4]),
    ] {
        let [first, second, channel, name] = texts;
        app.get(audit_url(&world))
            .acting_as(reader)
            .await
            .assert_inertia()
            // The newest first: the removal, the edit and the creation of each one.
            .equals("audit.rows.0.before.instruction", second)
            .equals("audit.rows.0.before.channel", channel)
            .equals("audit.rows.0.before.name", name)
            .equals("audit.rows.0.subject_name", name)
            .equals("audit.rows.1.subject_name", name)
            .equals("audit.rows.3.subject_name", "Pública")
            .missing("audit.rows.0.before.channel_id")
            .equals("audit.rows.1.before.instruction", first)
            .equals("audit.rows.1.after.instruction", second)
            .equals("audit.rows.2.after.instruction", first)
            .equals("audit.rows.3.before.instruction", "texto dois")
            .equals("audit.rows.4.after.instruction", "texto dois")
            .equals("audit.rows.5.after.instruction", "texto um");
    }

    Ok(())
}

#[laravel::test]
async fn the_reason_of_a_pause_reads_in_the_language_of_the_reader(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let agent = world.agent("ana-api", "/r").await?;
    app.post(format!("/workspaces/{}/routines", world.workspace.id))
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
    app.post(format!(
        "/workspaces/{}/routines/{}/pause",
        world.workspace.id, routine.id
    ))
    .acting_as(&world.owner)
    .await
    .assert_redirect();

    let name = &world.owner.name;
    app.get(audit_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("audit.rows.0.after.pause_reason", format!("Pausada por {name}."));

    let mut reader = world.owner.clone();
    update!(reader { locale: Locale::En }).await?;
    app.get(audit_url(&world))
        .acting_as(&reader)
        .await
        .assert_inertia()
        .equals("audit.rows.0.after.pause_reason", format!("Paused by {name}."));

    Ok(())
}
