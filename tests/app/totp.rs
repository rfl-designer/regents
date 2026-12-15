use crate::support;

use app::actions::accounts::link_tailscale;
use app::actions::totp::{self, TotpError, VERIFIED};
use app::models::{User, UserTotp, UserTotpFactory};
use app::support::totp::{code_at, from_base32, step_of};
use laravel::db;
use laravel::testing::prelude::*;
use serde_json::json;
use support::world::{World, world};

const LOGIN: &str = "tailscale-user-login";

fn page_url(world: &World) -> String {
    format!("/workspaces/{}/notifications", world.workspace.id)
}

fn code_now(secret_base32: &str) -> String {
    let secret = from_base32(secret_base32).expect("a Base32 secret");

    code_at(&secret, step_of(laravel::now().timestamp().as_second()))
}

fn wrong_code(secret_base32: &str) -> String {
    let right: u32 = code_now(secret_base32).parse().expect("six digits");

    format!("{:06}", (right + 500_000) % 1_000_000)
}

async fn row_of(user: &User) -> laravel::Result<Option<UserTotp>> {
    UserTotp::query().filter(UserTotp::user_id.eq(user.id)).first().await
}

async fn active_totp(user: &User) -> laravel::Result<UserTotp> {
    UserTotp::factory().for_(UserTotp::user, user).active().create().await
}

#[laravel::test]
async fn enrolling_shows_the_qr_code_and_keeps_the_secret_encrypted(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.post("/totp").acting_as(&world.owner).await.assert_redirect();

    let row = row_of(&world.owner).await?.expect("a pending TOTP");
    assert!(!row.is_active());
    let page = app.get(page_url(&world)).acting_as(&world.owner).await;
    let inertia = page.assert_inertia();
    assert!(
        inertia.page().encrypt_history,
        "the page with the secret stays encrypted in the history"
    );
    inertia
        .equals("totp.active", false)
        .equals("totp.enrollment.secret", row.secret.as_str())
        .has("totp.enrollment.uri")
        .has("totp.enrollment.qr_svg");
    let uri = inertia
        .prop("totp.enrollment.uri")
        .and_then(|uri| uri.as_str())
        .expect("a URI");
    assert!(uri.starts_with("otpauth://totp/Regents:"));
    assert!(uri.contains(&format!("secret={}", row.secret.as_str())));
    let svg = inertia
        .prop("totp.enrollment.qr_svg")
        .and_then(|svg| svg.as_str())
        .expect("an SVG");
    assert!(svg.contains("<svg"));

    let id = row.id;
    let stored = db::query!("SELECT secret FROM user_totps WHERE id = {id}")
        .scalar::<String>()
        .await?
        .expect("the secret is stored");
    assert!(!stored.contains(row.secret.as_str()));

    Ok(())
}

#[laravel::test]
async fn the_right_code_confirms_and_verifies_the_session_and_a_wrong_one_changes_nothing(
    app: Application,
) -> laravel::Result<()> {
    let world = world().await?;
    app.post("/totp").acting_as(&world.owner).await;
    let secret = row_of(&world.owner).await?.expect("pending").secret.to_string();

    app.put("/totp")
        .acting_as(&world.owner)
        .json(json!({ "code": wrong_code(&secret) }))
        .await
        .assert_invalid_messages(&[("code", "Código inválido.")]);
    assert!(!row_of(&world.owner).await?.expect("still pending").is_active());
    app.get(page_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("totp.enrollment.secret", secret.as_str());

    app.put("/totp")
        .acting_as(&world.owner)
        .json(json!({ "code": code_now(&secret) }))
        .await
        .assert_redirect()
        .assert_session_has(VERIFIED, world.owner.id)
        .assert_session_has("inertia.clear_history", true);

    let row = row_of(&world.owner).await?.expect("active");
    assert!(row.is_active());
    assert!(row.last_used_step.is_some());
    let page = app.get(page_url(&world)).acting_as(&world.owner).await;
    let inertia = page.assert_inertia();
    assert!(!inertia.page().encrypt_history);
    inertia
        .equals("totp.active", true)
        .equals("totp.enrollment", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn verify_refuses_a_pending_totp_and_the_same_code_twice(_app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let pending = UserTotp::factory().for_(UserTotp::user, &ana).create().await?;
    let bia = User::factory().create().await?;
    let active = active_totp(&bia).await?;

    assert!(matches!(
        totp::verify(&ana, &code_now(&pending.secret)).await,
        Err(TotpError::BadCode)
    ));

    let code = code_now(&active.secret);
    totp::verify(&bia, &code).await.expect("the first use holds");
    assert!(matches!(totp::verify(&bia, &code).await, Err(TotpError::BadCode)));

    Ok(())
}

#[laravel::test]
async fn enrolling_again_over_an_active_totp_is_refused(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let active = active_totp(&world.owner).await?;

    app.post("/totp")
        .acting_as(&world.owner)
        .await
        .assert_invalid_messages(&[("code", "O app autenticador já está cadastrado.")]);
    assert_eq!(
        row_of(&world.owner).await?.expect("kept").secret.as_str(),
        active.secret.as_str()
    );

    Ok(())
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn removing_needs_the_current_password_unless_the_linked_login_vouches(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    active_totp(&ana).await?;

    app.delete("/totp")
        .acting_as(&ana)
        .json(json!({}))
        .await
        .assert_invalid_messages(&[("current_password", "A senha atual não confere.")]);
    app.delete("/totp")
        .acting_as(&ana)
        .json(json!({ "current_password": "errada" }))
        .await
        .assert_invalid(&["current_password"]);
    app.delete("/totp")
        .acting_as(&ana)
        .header(LOGIN, "ana@example.com")
        .json(json!({}))
        .await
        .assert_invalid(&["current_password"]);
    assert!(row_of(&ana).await?.is_some());

    app.delete("/totp")
        .acting_as(&ana)
        .json(json!({ "current_password": "password" }))
        .await
        .assert_redirect()
        .assert_session_has("inertia.clear_history", true);
    assert!(row_of(&ana).await?.is_none());

    active_totp(&ana).await?;
    link_tailscale(&ana, "ana@example.com").await?;
    app.delete("/totp")
        .header(LOGIN, "ana@example.com")
        .json(json!({}))
        .await
        .assert_redirect();
    assert!(row_of(&ana).await?.is_none());

    Ok(())
}

#[laravel::test(app = app::testing::with_database_sessions)]
async fn removing_ends_the_other_sessions_and_renews_the_remember_cookie_here(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    active_totp(&ana).await?;
    let sign_in = || {
        app.post("/login")
            .form([("email", ana.email.as_str()), ("password", "password")])
    };
    let here = sign_in().await;
    let other = sign_in().await;
    let remembered = app
        .post("/login")
        .form([
            ("email", ana.email.as_str()),
            ("password", "password"),
            ("remember", "1"),
        ])
        .await;
    let old_cookie = remembered.cookie("remember_web").expect("a remember cookie");
    app.get("/workspaces/create")
        .with_cookies_from(&other)
        .await
        .assert_ok();

    let removal = app
        .delete("/totp")
        .with_cookies_from(&here)
        .json(json!({ "current_password": "password" }))
        .await;
    removal.assert_redirect().assert_session_has(VERIFIED, ana.id);

    app.get("/workspaces/create")
        .with_cookies_from(&other)
        .await
        .assert_redirect_to("/login");
    app.get("/workspaces/create")
        .cookie("remember_web", &old_cookie)
        .await
        .assert_redirect_to("/login");
    app.get("/workspaces/create")
        .with_cookies_from(&removal)
        .await
        .assert_ok()
        .assert_authenticated_as(&ana);
    let new_cookie = removal.cookie("remember_web").expect("a new remember cookie");
    assert_ne!(new_cookie, old_cookie);
    app.get("/workspaces/create")
        .cookie("remember_web", &new_cookie)
        .await
        .assert_ok()
        .assert_authenticated_as(&ana);

    Ok(())
}

#[laravel::test]
async fn removing_leaves_the_totp_of_another_user(_app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    active_totp(&ana).await?;
    active_totp(&bia).await?;

    totp::remove(&ana).await?;

    assert!(row_of(&ana).await?.is_none());
    assert!(totp::is_active_for(&bia).await?);
    assert_eq!(
        UserTotpFactory::SECRET,
        row_of(&bia).await?.expect("kept").secret.as_str()
    );

    Ok(())
}

#[laravel::test]
async fn a_pending_enrollment_is_cancelled_without_the_password(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    app.post("/totp").acting_as(&world.owner).await;

    app.delete("/totp")
        .acting_as(&world.owner)
        .json(json!({}))
        .await
        .assert_redirect();
    assert!(
        row_of(&world.owner).await?.is_some(),
        "removing is only for an active TOTP"
    );

    app.delete("/totp/enrollment")
        .acting_as(&world.owner)
        .await
        .assert_redirect()
        .assert_session_has("inertia.clear_history", true);

    assert!(row_of(&world.owner).await?.is_none());
    app.get(page_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("totp.active", false)
        .equals("totp.enrollment", serde_json::Value::Null);

    Ok(())
}

#[laravel::test]
async fn a_late_cancel_leaves_an_active_totp(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    active_totp(&world.owner).await?;

    app.delete("/totp/enrollment")
        .acting_as(&world.owner)
        .await
        .assert_redirect();

    assert!(row_of(&world.owner).await?.is_some_and(|row| row.is_active()));

    Ok(())
}

#[laravel::test]
async fn the_sixth_try_in_a_minute_is_an_error_of_the_field(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    app.post("/totp").acting_as(&world.owner).await;
    let secret = row_of(&world.owner)
        .await?
        .expect("a pending TOTP")
        .secret
        .as_str()
        .to_owned();

    for _ in 0..5 {
        app.put("/totp")
            .acting_as(&world.owner)
            .json(json!({ "code": wrong_code(&secret) }))
            .await
            .assert_invalid_messages(&[("code", "Código inválido.")]);
    }
    app.put("/totp")
        .acting_as(&world.owner)
        .json(json!({ "code": code_now(&secret) }))
        .await
        .assert_invalid_messages(&[("code", "Muitas tentativas. Espere um minuto e tente de novo.")]);

    assert!(row_of(&world.owner).await?.is_some_and(|row| !row.is_active()));

    Ok(())
}

#[laravel::test]
async fn a_refused_code_is_not_kept_as_old_input(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    app.post("/totp").acting_as(&world.owner).await;
    let secret = row_of(&world.owner)
        .await?
        .expect("a pending TOTP")
        .secret
        .as_str()
        .to_owned();

    app.put("/totp")
        .acting_as(&world.owner)
        .header("referer", page_url(&world))
        .form(json!({ "code": wrong_code(&secret) }))
        .await
        .assert_redirect()
        .assert_session_missing_input("code");

    Ok(())
}

#[laravel::test]
async fn the_sixth_password_in_a_minute_is_an_error_of_the_field(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    active_totp(&world.owner).await?;

    for _ in 0..5 {
        app.delete("/totp")
            .acting_as(&world.owner)
            .json(json!({ "current_password": "errada" }))
            .await
            .assert_invalid_messages(&[("current_password", "A senha atual não confere.")]);
    }
    app.delete("/totp")
        .acting_as(&world.owner)
        .json(json!({ "current_password": "password" }))
        .await
        .assert_invalid_messages(&[(
            "current_password",
            "Muitas tentativas. Espere um minuto e tente de novo.",
        )]);

    assert!(row_of(&world.owner).await?.is_some_and(|row| row.is_active()));

    Ok(())
}

#[laravel::test]
async fn confirming_again_over_an_active_totp_is_refused(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let active = active_totp(&world.owner).await?;

    app.put("/totp")
        .acting_as(&world.owner)
        .json(json!({ "code": code_now(&active.secret) }))
        .await
        .assert_invalid_messages(&[("code", "Código inválido.")]);

    let row = row_of(&world.owner).await?.expect("still active");
    assert_eq!(row.confirmed_at, active.confirmed_at);
    assert_eq!(row.last_used_step, active.last_used_step);

    Ok(())
}
