use app::actions::totp::{self, ConfirmedTotp, RESET, VERIFIED};
use app::models::{TotpResetToken, User, UserTotp, UserTotpFactory};
use app::support::totp::{code_at, from_base32, step_of};
use laravel::testing::prelude::*;
use laravel::testing::{TestRequest, TestResponse};
use laravel::time::ToSpan;
use serde_json::Value;

const FUNNEL: (&str, &str) = ("tailscale-funnel-request", "?1");
const INVALID: &str = "totp_reset/Invalid";
const SHOW: &str = "totp_reset/Show";
const EXPIRED: &str = "O tempo para o código acabou. Digite a senha de novo.";

async fn user_with_totp() -> laravel::Result<User> {
    let user = User::factory().create().await?;
    UserTotp::factory()
        .for_(UserTotp::user, &user)
        .active()
        .create()
        .await?;

    Ok(user)
}

async fn totp_of(user: &User) -> laravel::Result<Option<UserTotp>> {
    UserTotp::query().filter(UserTotp::user_id.eq(user.id)).first().await
}

/// Runs the command and returns the path of the link it prints.
async fn reset(app: &Application, user: &User) -> String {
    let command = app
        .command(&format!("user:reset-totp {}", user.email.to_uppercase()))
        .await;
    command
        .assert_successful()
        .assert_error_output_contains(&format!("Every session of {} ended.", user.email));
    let url = command
        .output()
        .split_whitespace()
        .find(|word| word.contains("/totp-reset/"))
        .expect("the command prints the link");

    url[url.find("/totp-reset/").expect("a path")..].to_string()
}

fn get(app: &Application, path: &str) -> TestRequest {
    app.get(path).header(FUNNEL.0, FUNNEL.1)
}

fn password(app: &Application, link: &str, password: &str) -> TestRequest {
    app.post(link).header(FUNNEL.0, FUNNEL.1).form([("password", password)])
}

fn confirm(app: &Application, link: &str, code: &str) -> TestRequest {
    app.post(format!("{link}/confirm"))
        .header(FUNNEL.0, FUNNEL.1)
        .form([("code", code)])
}

fn code_of(secret: &str) -> String {
    let secret = from_base32(secret).expect("a Base32 secret");

    code_at(&secret, step_of(laravel::now().timestamp().as_second()))
}

fn wrong_code_of(secret: &str) -> String {
    let right: u32 = code_of(secret).parse().expect("six digits");

    format!("{:06}", (right + 500_000) % 1_000_000)
}

async fn assert_invalid_link(app: &Application, link: &str) {
    get(app, link).await.assert_ok().assert_inertia().component(INVALID);
    password(app, link, "password")
        .await
        .assert_session_missing(RESET)
        .assert_guest()
        .assert_inertia()
        .component(INVALID);
}

async fn enrollment_secret(app: &Application, link: &str, session: &TestResponse) -> String {
    let page = get(app, link).with_cookies_from(session).await;
    let inertia = page.assert_inertia();
    inertia.component(SHOW).has("enrollment.uri").has("enrollment.qr_svg");

    inertia
        .prop("enrollment.secret")
        .and_then(|secret| secret.as_str())
        .expect("the secret of the new TOTP")
        .to_string()
}

#[laravel::test(app = app::testing::with_database_sessions)]
async fn the_command_removes_the_totp_and_ends_every_session(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let signed_in = app
        .post("/login")
        .form([
            ("email", ana.email.as_str()),
            ("password", "password"),
            ("remember", "1"),
        ])
        .await;
    let remember = signed_in.cookie("remember_web").expect("a remember cookie");
    app.get("/workspaces/create")
        .with_cookies_from(&signed_in)
        .await
        .assert_ok();

    reset(&app, &ana).await;

    assert!(totp_of(&ana).await?.is_none());
    app.get("/workspaces/create")
        .with_cookies_from(&signed_in)
        .await
        .assert_redirect_to("/login");
    app.get("/workspaces/create")
        .cookie("remember_web", &remember)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_second_reset_ends_the_link_of_the_first(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let first = reset(&app, &ana).await;
    let second = reset(&app, &ana).await;

    assert_invalid_link(&app, &first).await;
    get(&app, &second).await.assert_inertia().component(SHOW);

    Ok(())
}

#[laravel::test]
async fn an_unknown_email_fails_and_an_unknown_link_is_not_found(app: Application) -> laravel::Result<()> {
    app.command("user:reset-totp nobody@example.com").await.assert_failed();
    app.get("/totp-reset/never-issued").await.assert_not_found();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_link_takes_the_password_and_a_code_and_signs_in_once(
    app: Application,
) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;
    let page = get(&app, &link).await;
    page.assert_inertia()
        .component(SHOW)
        .equals("name", ana.name.as_str())
        .missing("enrollment");

    let typed = password(&app, &link, "password").await;
    typed.assert_redirect_to(&link).assert_guest();
    let secret = enrollment_secret(&app, &link, &typed).await;
    assert_ne!(secret, UserTotpFactory::SECRET);
    assert!(totp_of(&ana).await?.is_none(), "no TOTP before the code");

    confirm(&app, &link, &wrong_code_of(&secret))
        .with_cookies_from(&typed)
        .await
        .assert_invalid_messages(&[("code", "Código inválido.")])
        .assert_guest();
    assert_eq!(enrollment_secret(&app, &link, &typed).await, secret);
    typed.assert_session_where(RESET, |pending: Value| !pending.to_string().contains(&secret));
    let page = get(&app, &link).with_cookies_from(&typed).await;
    assert!(
        page.assert_inertia().page().encrypt_history,
        "the page with the secret stays encrypted in the history"
    );

    let done = confirm(&app, &link, &code_of(&secret)).with_cookies_from(&typed).await;
    done.assert_redirect_to("/")
        .assert_authenticated_as(&ana)
        .assert_cookie_present("remember_web")
        .assert_session_has(VERIFIED, ana.id)
        .assert_session_missing(RESET);
    let totp = totp_of(&ana).await?.expect("the new TOTP");
    assert!(totp.is_active());
    assert_eq!(totp.secret.as_str(), secret);
    get(&app, "/workspaces/create")
        .with_cookies_from(&done)
        .await
        .assert_ok();

    assert_invalid_link(&app, &link).await;
    confirm(&app, &link, &code_of(&secret))
        .await
        .assert_redirect_to(&link)
        .assert_guest();

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_link_older_than_24_hours_is_refused(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;

    app.travel(25.hours());

    assert_invalid_link(&app, &link).await;

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_wrong_password_opens_no_enrollment_and_the_sixth_in_a_minute_is_throttled(
    app: Application,
) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;

    for _ in 0..5 {
        password(&app, &link, "not-the-password")
            .await
            .assert_invalid_messages(&[("password", "Senha inválida.")])
            .assert_session_missing(RESET);
    }
    password(&app, &link, "password")
        .await
        .assert_status(429)
        .assert_session_missing(RESET);

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_disabled_user_gets_nothing_from_the_link(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;
    let typed = password(&app, &link, "password").await;
    let secret = enrollment_secret(&app, &link, &typed).await;

    app.command(&format!("user:disable {} --force", ana.email))
        .await
        .assert_successful();

    assert_invalid_link(&app, &link).await;
    confirm(&app, &link, &code_of(&secret))
        .with_cookies_from(&typed)
        .await
        .assert_redirect_to(&link)
        .assert_guest();
    assert!(totp_of(&ana).await?.is_none());

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_totp_set_up_after_the_reset_ends_the_link(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;
    let typed = password(&app, &link, "password").await;
    let secret = enrollment_secret(&app, &link, &typed).await;

    UserTotp::factory().for_(UserTotp::user, &ana).active().create().await?;

    assert_invalid_link(&app, &link).await;
    confirm(&app, &link, &code_of(&secret))
        .with_cookies_from(&typed)
        .await
        .assert_redirect_to(&link)
        .assert_guest();
    assert_eq!(
        totp_of(&ana).await?.expect("the other TOTP").secret.as_str(),
        UserTotpFactory::SECRET
    );

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_code_sent_more_than_900_seconds_after_the_password_asks_for_it_again(
    app: Application,
) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;
    let typed = password(&app, &link, "password").await;
    let secret = enrollment_secret(&app, &link, &typed).await;

    app.travel(901.seconds());
    get(&app, &link)
        .with_cookies_from(&typed)
        .await
        .assert_inertia()
        .component(SHOW)
        .missing("enrollment");
    let late = confirm(&app, &link, &code_of(&secret)).with_cookies_from(&typed).await;
    late.assert_redirect_to(&link)
        .assert_session_has("status", EXPIRED)
        .assert_session_missing(RESET)
        .assert_guest();
    get(&app, &link)
        .with_cookies_from(&late)
        .await
        .assert_inertia()
        .component(SHOW)
        .equals("status", EXPIRED)
        .missing("enrollment");
    assert!(totp_of(&ana).await?.is_none());

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn the_code_of_one_link_does_not_complete_another(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let first = reset(&app, &ana).await;
    let typed = password(&app, &first, "password").await;
    let secret = enrollment_secret(&app, &first, &typed).await;
    let second = reset(&app, &ana).await;

    confirm(&app, &second, &code_of(&secret))
        .with_cookies_from(&typed)
        .await
        .assert_redirect_to(&second)
        .assert_guest();
    assert!(totp_of(&ana).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_link_is_spent_only_once(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let link = TotpResetToken::factory()
        .for_(TotpResetToken::user, &ana)
        .create()
        .await?;
    let confirmed = |secret: &[u8]| ConfirmedTotp {
        secret: secret.to_vec(),
        step: 1,
    };

    assert!(totp::redeem_reset(&link, &ana, &confirmed(b"12345678901234567890")).await?);
    let first = totp_of(&ana).await?.expect("the new TOTP");
    // Without the TOTP again, only the spent link refuses the second call.
    totp::remove(&ana).await?;
    assert!(!totp::redeem_reset(&link, &ana, &confirmed(b"09876543210987654321")).await?);

    assert!(first.is_active());
    assert!(totp_of(&ana).await?.is_none());
    app.assert_database_count("totp_reset_tokens", 1).await;

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn a_new_password_ends_the_step_that_the_old_one_opened(app: Application) -> laravel::Result<()> {
    let ana = user_with_totp().await?;
    let link = reset(&app, &ana).await;
    let typed = password(&app, &link, "password").await;
    let secret = enrollment_secret(&app, &link, &typed).await;

    app.command(&format!("user:reset-password {}", ana.email))
        .expects_password("New password", "uma-senha-nova")
        .await
        .assert_successful();

    get(&app, &link)
        .with_cookies_from(&typed)
        .await
        .assert_inertia()
        .component(SHOW)
        .missing("enrollment");
    confirm(&app, &link, &code_of(&secret))
        .with_cookies_from(&typed)
        .await
        .assert_redirect_to(&link)
        .assert_session_missing(RESET)
        .assert_guest();
    assert!(totp_of(&ana).await?.is_none());

    Ok(())
}

#[laravel::test]
async fn a_password_changed_before_the_link_is_spent_refuses_it(app: Application) -> laravel::Result<()> {
    let checked = User::factory().create().await?;
    let link = TotpResetToken::factory()
        .for_(TotpResetToken::user, &checked)
        .create()
        .await?;
    app.command(&format!("user:reset-password {}", checked.email))
        .expects_password("New password", "uma-senha-nova")
        .await
        .assert_successful();

    let confirmed = ConfirmedTotp {
        secret: b"12345678901234567890".to_vec(),
        step: 1,
    };
    assert!(!totp::redeem_reset(&link, &checked, &confirmed).await?);
    assert!(totp_of(&checked).await?.is_none());

    Ok(())
}
