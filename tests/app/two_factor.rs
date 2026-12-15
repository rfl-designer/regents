use app::actions::totp::VERIFIED;
use app::models::{User, UserTotp, UserTotpFactory};
use app::support::totp::{code_at, from_base32, step_of};
use laravel::testing::TestRequest;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;

const FUNNEL: (&str, &str) = ("tailscale-funnel-request", "?1");
const WRONG_CODE: &str = "Código inválido.";
const NEEDS_APP: &str = "Pela internet, esta conta precisa de um app autenticador. Cadastre um na tela de preferências, a partir da Tailnet.";

fn code_now() -> String {
    let secret = from_base32(UserTotpFactory::SECRET).expect("a Base32 secret");

    code_at(&secret, step_of(laravel::now().timestamp().as_second()))
}

fn wrong_code() -> String {
    let right: u32 = code_now().parse().expect("six digits");

    format!("{:06}", (right + 500_000) % 1_000_000)
}

async fn user_with_totp() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    UserTotp::factory()
        .for_(UserTotp::user, &user)
        .active()
        .create()
        .await?;

    Ok(user)
}

fn login(app: &Application, user: &User, funnel: bool, remember: bool) -> TestRequest {
    let mut form = vec![("email", user.email.clone()), ("password", "password".to_string())];
    if remember {
        form.push(("remember", "1".to_string()));
    }
    let request = app.post("/login");
    let request = if funnel {
        request.header(FUNNEL.0, FUNNEL.1)
    } else {
        request
    };

    request.form(form)
}

fn challenge(app: &Application, code: &str) -> TestRequest {
    app.post("/two-factor")
        .header(FUNNEL.0, FUNNEL.1)
        .form([("code", code)])
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_password_and_the_code_log_in(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;

    let password = login(&app, &user, true, false).await;
    password.assert_redirect_to("/two-factor").assert_guest();

    let page = app
        .get("/two-factor")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&password)
        .await;
    page.assert_inertia()
        .equals("signed_in", false)
        .equals("needs_enrollment", false);

    let code = challenge(&app, &code_now()).with_cookies_from(&password).await;
    code.assert_redirect_to("/")
        .assert_authenticated_as(&user)
        .assert_session_has(VERIFIED, user.id);

    app.get("/workspaces/create")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&code)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_wrong_code_is_refused_and_the_sixth_in_a_minute_is_throttled(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;
    let password = login(&app, &user, true, false).await;

    for _ in 0..5 {
        challenge(&app, &wrong_code())
            .with_cookies_from(&password)
            .await
            .assert_invalid_messages(&[("code", WRONG_CODE)])
            .assert_guest();
    }
    challenge(&app, &wrong_code())
        .with_cookies_from(&password)
        .await
        .assert_status(429);

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn remember_me_survives_the_code(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;
    let password = login(&app, &user, true, true).await;

    password.assert_cookie_missing("remember_web");
    challenge(&app, &code_now())
        .with_cookies_from(&password)
        .await
        .assert_cookie_present("remember_web");

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_code_sent_301_seconds_after_the_password_ends_the_attempt(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;
    let password = login(&app, &user, true, false).await;

    app.travel(301.seconds());
    let late = challenge(&app, &code_now()).with_cookies_from(&password).await;
    late.assert_redirect_to("/login")
        .assert_session_has("status", "O tempo para o código acabou. Entre de novo.")
        .assert_guest();

    challenge(&app, &code_now())
        .with_cookies_from(&late)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn the_notice_of_a_late_code_follows_the_language_of_the_browser(app: Application) -> laravel::Result<()> {
    for (language, notice) in [
        ("en-US,en;q=0.9", "The time for the code ran out. Sign in again."),
        ("pt-BR,pt;q=0.9", "O tempo para o código acabou. Entre de novo."),
    ] {
        let user = user_with_totp().await?;
        let password = login(&app, &user, true, false).await;
        app.travel(301.seconds());
        let late = challenge(&app, &code_now()).with_cookies_from(&password).await;

        app.get("/login")
            .header(FUNNEL.0, FUNNEL.1)
            .header("accept-language", language)
            .with_cookies_from(&late)
            .await
            .assert_inertia()
            .equals("status", notice);
    }

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_a_user_without_a_totp_does_not_log_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    login(&app, &user, true, false)
        .await
        .assert_invalid_messages(&[("email", NEEDS_APP)])
        .assert_guest();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn on_the_tailnet_the_password_alone_still_logs_in(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;

    login(&app, &user, false, false)
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_session_from_the_tailnet_must_pass_the_code_to_use_funnel(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;
    let opened = login(&app, &user, false, false).await;
    let through_funnel = |path: &'static str| app.get(path).header(FUNNEL.0, FUNNEL.1).with_cookies_from(&opened);

    let page = through_funnel("/two-factor").await;
    let challenge_page = page.assert_inertia();
    challenge_page
        .equals("signed_in", true)
        .equals("needs_enrollment", false);
    // With an outdated asset version, Inertia itself answers 409 to the same URL before any route middleware.
    let version = challenge_page.page().version.clone();

    through_funnel("/workspaces/create")
        .header("accept", "text/html")
        .await
        .assert_redirect_to("/two-factor");
    through_funnel("/workspaces/create")
        .header("x-inertia", "true")
        .header("x-inertia-version", version)
        .await
        .assert_status(409)
        .assert_header("x-inertia-location", "/two-factor");
    through_funnel("/workspaces/create")
        .header("accept", "application/json")
        .await
        .assert_status(403);

    let code = challenge(&app, &code_now()).with_cookies_from(&opened).await;
    code.assert_redirect_to("/workspaces/create")
        .assert_session_has(VERIFIED, user.id);
    through_funnel("/workspaces/create").await.assert_ok();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn only_a_navigation_is_sent_to_the_code_and_kept_as_the_way_back(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;
    let opened = login(&app, &user, false, false).await;
    let through_funnel = |path: &'static str, accept: &'static str| {
        app.get(path)
            .header(FUNNEL.0, FUNNEL.1)
            .header("accept", accept)
            .with_cookies_from(&opened)
    };

    through_funnel(
        "/workspaces/create",
        "text/html,application/xhtml+xml,application/xml;q=0.9,image/avif,image/webp,*/*;q=0.8",
    )
    .await
    .assert_redirect_to("/two-factor");
    for accept in [
        "image/avif,image/webp,image/apng,image/svg+xml,image/*,*/*;q=0.8",
        "*/*",
        "text/event-stream",
    ] {
        through_funnel("/workspaces/1/attachments/1", accept)
            .await
            .assert_status(403);
    }

    challenge(&app, &code_now())
        .with_cookies_from(&opened)
        .await
        .assert_redirect_to("/workspaces/create");

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn an_unverified_session_can_still_log_out_through_funnel(app: Application) -> laravel::Result<()> {
    let user = user_with_totp().await?;
    let opened = login(&app, &user, false, false).await;

    app.delete("/logout")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&opened)
        .await
        .assert_redirect_to("/login")
        .assert_guest();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_session_without_a_totp_is_told_to_enroll_from_the_tailnet(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let opened = login(&app, &user, false, false).await;

    app.get("/two-factor")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&opened)
        .await
        .assert_inertia()
        .equals("needs_enrollment", true)
        .equals("signed_in", true);
    challenge(&app, &code_now())
        .with_cookies_from(&opened)
        .await
        .assert_invalid_messages(&[("code", WRONG_CODE)]);
    app.get("/sw.js")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&opened)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn confirming_the_first_totp_on_the_tailnet_verifies_the_session_for_funnel(
    app: Application,
) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let opened = login(&app, &user, false, false).await;
    app.post("/totp").with_cookies_from(&opened).await.assert_redirect();
    let secret = UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id))
        .first_or_fail()
        .await?
        .secret_bytes();
    let code = code_at(&secret, step_of(laravel::now().timestamp().as_second()));

    app.put("/totp")
        .with_cookies_from(&opened)
        .json(json!({ "code": code }))
        .await
        .assert_redirect();

    app.get("/workspaces/create")
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&opened)
        .await
        .assert_ok();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn the_preferences_page_says_whether_public_access_is_on(app: Application) -> laravel::Result<()> {
    let world = crate::support::world::world().await?;

    app.get(format!("/workspaces/{}/notifications", world.workspace.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("totp.public_access", true);

    Ok(())
}

#[laravel::test(app = app::testing::behind_tailscale)]
async fn the_preferences_page_says_public_access_is_off(app: Application) -> laravel::Result<()> {
    let world = crate::support::world::world().await?;

    app.get(format!("/workspaces/{}/notifications", world.workspace.id))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("totp.public_access", false);

    Ok(())
}
