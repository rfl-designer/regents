use crate::support;

use app::actions::accounts::{disable_user, link_tailscale};
use app::actions::audit_trail::{self, Filters};
use app::events::MembershipChanged;
use app::models::{Device, DeviceState, Invitation, InvitationRole, User};
use laravel::event;
use laravel::http::Method;
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::{World, world};

const LOGIN: &str = "tailscale-user-login";
const FUNNEL: &str = "tailscale-funnel-request";
const TOKEN: &str = "z9y8x7w6v5u4t3s2r1q0p9o8n7m6l5k4j3i2h1g0f9e";

async fn fresh(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

async fn linked(login: &str) -> laravel::Result<User> {
    let user = User::factory().create().await?;
    assert!(link_tailscale(&user, login).await?);

    fresh(&user).await
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn a_linked_login_signs_its_user_in_and_ends_the_session_of_another(app: Application) -> laravel::Result<()> {
    let ana = linked("ana@example.com").await?;
    let bia = User::factory().create().await?;

    app.get("/workspaces/create")
        .header(LOGIN, "ana@example.com")
        .await
        .assert_ok()
        .assert_authenticated_as(&ana);

    let login = app
        .post("/login")
        .form([
            ("email", bia.email.as_str()),
            ("password", "password"),
            ("remember", "1"),
        ])
        .await;
    app.get("/workspaces/create")
        .with_cookies_from(&login)
        .header(LOGIN, "ana@example.com")
        .await
        .assert_authenticated_as(&ana);

    Ok(())
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn a_login_without_a_link_is_ignored_even_when_it_equals_an_email(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    app.get("/")
        .header(LOGIN, &ana.email)
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.get("/workspaces/create")
        .acting_as(&ana)
        .header(LOGIN, "stranger@example.com")
        .await
        .assert_ok();
    app.assert_database_count("users", 1).await;

    Ok(())
}

#[laravel::test]
async fn the_header_means_nothing_outside_tailscale_serve(app: Application) -> laravel::Result<()> {
    let ana = linked("ana@example.com").await?;

    app.get("/")
        .header(LOGIN, "ana@example.com")
        .await
        .assert_redirect_to("/login")
        .assert_guest();
    app.post("/tailscale-link")
        .acting_as(&ana)
        .header(LOGIN, "other@example.com")
        .await
        .assert_invalid(&["tailscale"]);

    Ok(())
}

fn preflight(app: &Application, path: &str) -> TestRequest {
    app.request(Method::OPTIONS, path)
        .header("origin", "https://example.com")
        .header("access-control-request-method", "POST")
}

#[laravel::test]
async fn a_cors_preflight_from_funnel_is_refused_too(app: Application) {
    preflight(&app, "/api/device/pairings")
        .header(FUNNEL, "?1")
        .await
        .assert_forbidden();
}

#[laravel::test(app = app::testing::with_public_access)]
async fn with_public_access_a_cors_preflight_from_funnel_still_misses_the_device_api(app: Application) {
    preflight(&app, "/api/device/pairings")
        .header(FUNNEL, "?1")
        .await
        .assert_forbidden();
    let status = preflight(&app, "/api/device/pairings").await.status();
    assert_ne!(status, 403, "the Tailnet preflight answers");
}

#[laravel::test]
async fn a_request_from_funnel_is_refused_on_every_route(app: Application) {
    for path in ["/login", "/api/device/channel"] {
        app.get(path)
            .header("tailscale-funnel-request", "?1")
            .await
            .assert_status(403);
    }
}

#[laravel::test(app = app::testing::with_public_access)]
async fn with_public_access_the_funnel_reaches_the_login_but_never_a_device_route(app: Application) {
    app.get("/login").header(FUNNEL, "?1").await.assert_ok();

    let device_routes = [
        (Method::POST, "/api/device/pairings"),
        (Method::POST, "/api/device/pairings/token"),
        (Method::DELETE, "/api/device"),
        (Method::GET, "/api/device/channel"),
        (Method::GET, "/device/install.sh"),
        (Method::GET, "/device/install.sh/"),
        (Method::GET, "/api/device/channel/"),
    ];
    for (method, path) in device_routes {
        app.request(method.clone(), path)
            .header(FUNNEL, "?1")
            .await
            .assert_forbidden();
        let status = app.request(method, path).await.status();
        assert_ne!(status, 403, "{path} answers the Tailnet");
    }
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn the_user_links_the_login_of_the_connection_and_removes_it(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;

    app.post("/tailscale-link")
        .acting_as(&ana)
        .header(LOGIN, "=?utf-8?q?jo=C3=A3o@example.com?=")
        .await
        .assert_redirect();
    assert_eq!(fresh(&ana).await?.tailscale_login.as_deref(), Some("joão@example.com"));
    assert!(
        !link_tailscale(&bia, "joão@example.com").await?,
        "one login has one User"
    );

    app.post("/tailscale-link")
        .acting_as(&bia)
        .await
        .assert_invalid(&["tailscale"]);
    let ana = fresh(&ana).await?;
    app.delete("/tailscale-link").acting_as(&ana).await.assert_redirect();
    assert_eq!(fresh(&ana).await?.tailscale_login, None);

    Ok(())
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn a_new_password_needs_the_old_one_unless_the_linked_login_vouches(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let other_device = app
        .post("/login")
        .form([("email", ana.email.as_str()), ("password", "password")])
        .await;
    let change = |current: Option<&str>, password: &str| json!({ "current_password": current, "password": password });

    app.put("/password")
        .acting_as(&ana)
        .json(change(Some("errada"), "uma-senha-nova"))
        .await
        .assert_invalid(&["current_password"]);
    app.put("/password")
        .acting_as(&ana)
        .header(LOGIN, "ana@example.com")
        .json(change(None, "uma-senha-nova"))
        .await
        .assert_invalid(&["current_password"]);
    app.put("/password")
        .acting_as(&ana)
        .json(change(Some("password"), "uma-senha-nova"))
        .await
        .assert_redirect();
    app.get("/")
        .with_cookies_from(&other_device)
        .await
        .assert_redirect_to("/login");

    link_tailscale(&ana, "ana@example.com").await?;
    app.put("/password")
        .header(LOGIN, "ana@example.com")
        .json(change(None, "outra-senha-nova"))
        .await
        .assert_redirect();
    app.post("/login")
        .form([("email", ana.email.as_str()), ("password", "outra-senha-nova")])
        .await
        .assert_authenticated_as(&ana);

    Ok(())
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn accepting_an_invitation_links_the_login_only_when_the_box_is_marked(app: Application) -> laravel::Result<()> {
    let World { workspace, member, .. } = world().await?;
    let url = format!("/invitations/{TOKEN}");
    let invite = async || {
        Invitation::factory()
            .for_(Invitation::workspace, &workspace)
            .for_(Invitation::created_by, &member)
            .state(|invitation, _| invitation.role(InvitationRole::Member))
            .token(TOKEN)
            .create()
            .await
    };
    let invitation = invite().await?;

    app.get(&url)
        .header(LOGIN, "bia@example.com")
        .await
        .assert_inertia()
        .equals("tailscale_login", "bia@example.com");
    app.post(&url)
        .header(LOGIN, "bia@example.com")
        .form([
            ("name", "Bia"),
            ("email", "bia@example.com"),
            ("password", "uma-senha-longa"),
            ("link_tailscale", "1"),
        ])
        .await
        .assert_redirect();
    let bia = User::query()
        .filter(User::email.eq("bia@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(bia.tailscale_login.as_deref(), Some("bia@example.com"));

    invitation.delete().await?;
    invite().await?;
    app.post(&url)
        .header(LOGIN, "caio@example.com")
        .form([
            ("name", "Caio"),
            ("email", "caio@example.com"),
            ("password", "uma-senha-longa"),
        ])
        .await
        .assert_redirect();
    let caio = User::query()
        .filter(User::email.eq("caio@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(caio.tailscale_login, None);

    Ok(())
}

#[laravel::test]
async fn a_new_password_has_at_least_12_characters(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    app.put("/password")
        .acting_as(&ana)
        .json(json!({ "current_password": "password", "password": "onze-chars!" }))
        .await
        .assert_invalid_messages(&[("password", "A senha tem no mínimo 12 caracteres.")]);
    app.put("/password")
        .acting_as(&ana)
        .json(json!({ "current_password": "password", "password": "doze-chars!!" }))
        .await
        .assert_valid(&["password"]);

    Ok(())
}

#[laravel::test]
async fn the_host_resets_a_password_and_the_audit_names_the_cli(app: Application) -> laravel::Result<()> {
    let World {
        workspace,
        member,
        owner: user,
        ..
    } = world().await?;
    let session = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    let events = event::fake();

    app.command(&format!("user:reset-password {}", user.email.to_uppercase()))
        .expects_password("New password", "uma-senha-nova")
        .await
        .assert_successful();

    events.assert_dispatched_times::<MembershipChanged>(1);
    app.get("/")
        .with_cookies_from(&session)
        .await
        .assert_redirect_to("/login");
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "uma-senha-nova")])
        .await
        .assert_authenticated_as(&user);
    app.assert_database_has(
        "audit_events",
        json!({
            "workspace_id": workspace.id, "user_id": null, "user_name": "CLI do host",
            "subject_type": "member", "subject_id": member.id, "action": "credential_changed",
        }),
    )
    .await;
    let authors = audit_trail::authors(&workspace).await?;
    let cli = authors
        .iter()
        .find(|author| author.name == "CLI do host")
        .expect("the CLI is an author");
    let filters = Filters {
        author: Some(cli.id),
        ..Filters::default()
    };
    let page = audit_trail::workspace_page(&workspace, &member, &filters, 1).await?;
    assert_eq!(page.rows.len(), 1);

    app.command("user:reset-password nobody@example.com")
        .await
        .assert_failed();

    Ok(())
}

#[laravel::test]
async fn disabling_a_user_takes_every_way_in_and_revokes_the_devices(app: Application) -> laravel::Result<()> {
    let World {
        owner: user,
        device,
        grant,
        ..
    } = world().await?;
    link_tailscale(&user, "ana@example.com").await?;
    let session = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;

    app.command(&format!("user:disable {}", user.email))
        .expects_confirmation(format!("Disable {} and revoke their Devices?", user.email), false)
        .await
        .assert_successful();
    assert_eq!(fresh(&user).await?.disabled_at, None);
    app.command(&format!("user:disable {} --force", user.email))
        .await
        .assert_successful();

    app.get("/")
        .with_cookies_from(&session)
        .await
        .assert_redirect_to("/login");
    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await
        .assert_guest();
    let disabled = fresh(&user).await?;
    assert!(disabled.disabled_at.is_some());
    assert_eq!(disabled.tailscale_login, None);
    assert_eq!(Device::find_or_fail(device.id).await?.state, DeviceState::Revoked);
    for (kind, id, action) in [("device", device.id, "revoked"), ("device_grant", grant.id, "revoked")] {
        app.assert_database_has(
            "audit_events",
            json!({ "subject_type": kind, "subject_id": id, "action": action, "user_id": null }),
        )
        .await;
    }

    disable_user(&user).await?;
    // The 3 above and the `created` event of the `Maestro` of the workspace.
    app.assert_database_count("audit_events", 4).await;

    Ok(())
}
