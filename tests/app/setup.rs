use app::actions::totp::{PENDING_SIGNUP, VERIFIED};
use app::models::{Channel, Member, MemberRole, SetupToken, User, UserTotp, Workspace};
use app::support::totp::{code_at, from_base32, step_of};
use laravel::hash;
use laravel::testing::TestResponse;
use laravel::testing::prelude::*;
use serde_json::Value;

const TOKEN: &str = "a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0u1v";
const URL: &str = "/setup/a1b2c3d4e5f6g7h8i9j0k1l2m3n4o5p6q7r8s9t0u1v";

fn form(email: &str) -> [(&'static str, &str); 4] {
    [
        ("name", "  Rafael  "),
        ("email", email),
        ("password", "uma-senha-longa"),
        ("workspace_name", "Orquestra"),
    ]
}

async fn reload(token: &SetupToken) -> laravel::Result<SetupToken> {
    SetupToken::find_or_fail(token.id).await
}

async fn assert_nothing_created(app: &Application) {
    app.assert_database_count("users", 0).await;
    app.assert_database_count("workspaces", 0).await;
}

#[laravel::test]
async fn a_valid_token_creates_the_owner_and_the_workspace_and_logs_in(app: Application) -> laravel::Result<()> {
    let token = SetupToken::factory().token(TOKEN).create().await?;
    app.get(URL).await.assert_inertia().component("setup/Show");

    let response = app.post(URL).form(form("  Rafael@Example.COM ")).await;

    let user = User::query()
        .filter(User::email.eq("rafael@example.com"))
        .first_or_fail()
        .await?;
    assert_eq!(user.name, "Rafael");
    let workspace = Workspace::query()
        .filter(Workspace::name.eq("Orquestra"))
        .first_or_fail()
        .await?;
    let general = Channel::find_or_fail(workspace.default_channel_id.expect("default channel")).await?;
    assert_eq!(general.name, "geral");
    let owner = Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert_eq!(owner.role, MemberRole::Owner);
    response
        .assert_redirect_to(format!("/workspaces/{}/channels/{}", workspace.id, general.id))
        .assert_authenticated_as(&user)
        .assert_cookie_present("remember_web");
    assert!(reload(&token).await?.used_at.is_some());

    Ok(())
}

#[laravel::test]
async fn used_and_superseded_tokens_are_refused(app: Application) -> laravel::Result<()> {
    for (factory, token) in [
        (SetupToken::factory().used(), "a-used-token"),
        (SetupToken::factory().superseded(), "a-superseded-token"),
    ] {
        factory.token(token).create().await?;
        let url = format!("/setup/{token}");

        app.get(&url).await.assert_inertia().component("setup/Invalid");
        app.post(&url)
            .form(form("rafael@example.com"))
            .await
            .assert_inertia()
            .component("setup/Invalid");

        assert_nothing_created(&app).await;
    }

    Ok(())
}

#[laravel::test]
async fn a_token_older_than_24_hours_is_refused(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    app.travel(24.hours().minutes(1));

    app.get(URL).await.assert_inertia().component("setup/Invalid");
    app.post(URL)
        .form(form("rafael@example.com"))
        .await
        .assert_inertia()
        .component("setup/Invalid");
    assert_nothing_created(&app).await;

    Ok(())
}

#[laravel::test]
async fn an_unknown_token_responds_404(app: Application) {
    app.get(URL).await.assert_not_found();
    app.post(URL).form(form("rafael@example.com")).await.assert_not_found();
    assert_nothing_created(&app).await;
}

#[laravel::test]
async fn a_token_works_only_once(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;

    app.post(URL).form(form("rafael@example.com")).await.assert_redirect();
    app.post(URL)
        .form(form("outra@example.com"))
        .await
        .assert_inertia()
        .component("setup/Invalid");

    app.assert_database_count("users", 1).await;
    app.assert_database_count("workspaces", 1).await;

    Ok(())
}

#[laravel::test]
async fn an_existing_email_is_a_validation_error_and_keeps_the_token_valid(app: Application) -> laravel::Result<()> {
    let token = SetupToken::factory().token(TOKEN).create().await?;
    User::factory()
        .state(|user, _| user.email("taken@example.com"))
        .create()
        .await?;

    app.post(URL)
        .form(form("Taken@Example.com"))
        .await
        .assert_invalid_messages(&[("email", "Este e-mail já tem conta.")])
        .assert_guest();

    app.assert_database_count("users", 1).await;
    app.assert_database_count("workspaces", 0).await;
    assert!(reload(&token).await?.is_valid(laravel::now()));
    app.get(URL).await.assert_inertia().component("setup/Show");

    Ok(())
}

#[laravel::test]
async fn the_form_follows_the_input_rules(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let long = "a".repeat(81);

    app.post(URL)
        .form([
            ("name", "   "),
            ("email", "not-an-email"),
            ("password", "short"),
            ("workspace_name", long.as_str()),
        ])
        .await
        .assert_invalid(&["name", "email", "password", "workspace_name"]);
    assert_nothing_created(&app).await;

    Ok(())
}

#[laravel::test]
async fn a_password_of_11_characters_is_refused(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;

    app.post(URL)
        .form([
            ("name", "Rafael"),
            ("email", "rafael@example.com"),
            ("password", "onze-chars!"),
            ("workspace_name", "Orquestra"),
        ])
        .await
        .assert_invalid_messages(&[("password", "A senha tem no mínimo 12 caracteres.")]);
    assert_nothing_created(&app).await;

    Ok(())
}

#[laravel::test]
async fn the_setup_link_command_prints_a_working_url_and_supersedes_the_old_token(
    app: Application,
) -> laravel::Result<()> {
    let old = SetupToken::factory().create().await?;

    let command = app.command("setup:link").await;
    command.assert_successful();

    let origin = app.config().app.url.trim_end_matches('/');
    let path = command
        .output()
        .lines()
        .find_map(|line| line.trim().strip_prefix(origin))
        .filter(|path| path.starts_with("/setup/"))
        .expect("the command prints the setup URL");
    assert!(reload(&old).await?.superseded_at.is_some());

    app.post(path).form(form("rafael@example.com")).await.assert_redirect();
    app.assert_database_count("users", 1).await;

    Ok(())
}

#[laravel::test(app = app::testing::without_workspace)]
async fn setup_is_hidden_with_the_workspace_flag_off(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;

    app.get(URL).await.assert_not_found();
    app.post(URL).form(form("rafael@example.com")).await.assert_not_found();
    app.command("setup:link").await.assert_failed();
    app.assert_database_count("setup_tokens", 1).await;
    assert_nothing_created(&app).await;

    Ok(())
}

const FUNNEL: (&str, &str) = ("tailscale-funnel-request", "?1");

fn code_for(secret: &str) -> String {
    let secret = from_base32(secret).expect("a Base32 secret");

    code_at(&secret, step_of(laravel::now().timestamp().as_second()))
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_only_the_code_creates_the_owner_the_totp_and_the_workspace(
    app: Application,
) -> laravel::Result<()> {
    let token = SetupToken::factory().token(TOKEN).create().await?;

    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(form("rafael@example.com"))
        .await;

    details.assert_redirect_to(URL).assert_guest();
    assert_nothing_created(&app).await;
    assert!(reload(&token).await?.used_at.is_none());
    let page = app
        .get(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&details)
        .await;
    let page = page.assert_inertia();
    page.component("setup/Show");
    let secret = page
        .prop("enrollment.secret")
        .and_then(Value::as_str)
        .expect("the page shows the enrollment")
        .to_owned();

    let code = app
        .post(format!("{URL}/totp"))
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&details)
        .form([("code", code_for(&secret))])
        .await;

    let user = User::query()
        .filter(User::email.eq("rafael@example.com"))
        .first_or_fail()
        .await?;
    assert!(hash::check("uma-senha-longa", &user.password).await);
    let workspace = Workspace::query()
        .filter(Workspace::name.eq("Orquestra"))
        .first_or_fail()
        .await?;
    let owner = Member::query()
        .filter(Member::workspace_id.eq(workspace.id) & Member::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert_eq!(owner.role, MemberRole::Owner);
    let totp = UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert!(totp.confirmed_at.is_some());
    assert!(reload(&token).await?.used_at.is_some());
    code.assert_redirect_to(format!(
        "/workspaces/{}/channels/{}",
        workspace.id,
        workspace.default_channel_id.expect("a default channel")
    ))
    .assert_authenticated_as(&user)
    .assert_cookie_present("remember_web")
    .assert_session_has(VERIFIED, user.id)
    .assert_session_missing(PENDING_SIGNUP);

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn on_the_tailnet_setup_creates_the_owner_without_a_totp(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;

    let response = app.post(URL).form(form("rafael@example.com")).await;

    let user = User::query()
        .filter(User::email.eq("rafael@example.com"))
        .first_or_fail()
        .await?;
    response
        .assert_redirect()
        .assert_authenticated_as(&user)
        .assert_session_missing(PENDING_SIGNUP);
    app.assert_database_count("workspaces", 1).await;
    app.assert_database_count("user_totps", 0).await;

    Ok(())
}

/// TLC counterexample of `EveryTabShowsTheLiveSecret` (verify/tla/PendingSignup.tla): the details sent again from a
/// second tab of the same link keep the secret the first tab shows, so its code still creates the owner.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_a_second_tab_keeps_the_secret_the_first_tab_shows(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let first_tab = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(form("rafael@example.com"))
        .await;
    let page = app
        .get(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&first_tab)
        .await;
    let first_secret = page
        .assert_inertia()
        .prop("enrollment.secret")
        .and_then(Value::as_str)
        .expect("the first tab shows the enrollment")
        .to_owned();

    let second_tab = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&first_tab)
        .form(form("rafael@example.com"))
        .await;
    second_tab.assert_redirect_to(URL);
    let code = app
        .post(format!("{URL}/totp"))
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&second_tab)
        .form([("code", code_for(&first_secret))])
        .await;

    let user = User::query()
        .filter(User::email.eq("rafael@example.com"))
        .first_or_fail()
        .await?;
    code.assert_authenticated_as(&user);
    let totp = UserTotp::query()
        .filter(UserTotp::user_id.eq(user.id))
        .first_or_fail()
        .await?;
    assert!(totp.confirmed_at.is_some());

    Ok(())
}

/// Finding of the breaker agent: two tabs of one session with different details. The code of the first tab must not
/// create the account of the second one, whichever detail the second tab changed.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_details_that_change_in_a_second_tab_get_a_new_secret(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let first_tab = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(form("tab-a@example.com"))
        .await;
    let other_details = [
        [
            ("name", "Outra"),
            ("email", "tab-a@example.com"),
            ("password", "uma-senha-longa"),
            ("workspace_name", "Orquestra"),
        ],
        [
            ("name", "  Rafael  "),
            ("email", "tab-b@example.com"),
            ("password", "uma-senha-longa"),
            ("workspace_name", "Orquestra"),
        ],
        [
            ("name", "  Rafael  "),
            ("email", "tab-a@example.com"),
            ("password", "outra-senha-longa"),
            ("workspace_name", "Orquestra"),
        ],
        [
            ("name", "  Rafael  "),
            ("email", "tab-a@example.com"),
            ("password", "uma-senha-longa"),
            ("workspace_name", "Outro"),
        ],
    ];
    for details in other_details {
        // Each change is against the original details, not against the change before it.
        let base_tab = app
            .post(URL)
            .header(FUNNEL.0, FUNNEL.1)
            .with_cookies_from(&first_tab)
            .form(form("tab-a@example.com"))
            .await;
        let base_secret = secret_on_the_page(&app, &base_tab).await;
        let second_tab = app
            .post(URL)
            .header(FUNNEL.0, FUNNEL.1)
            .with_cookies_from(&base_tab)
            .form(details)
            .await;
        let second_secret = secret_on_the_page(&app, &second_tab).await;
        assert_ne!(base_secret, second_secret, "other details, same secret: {details:?}");

        app.post(format!("{URL}/totp"))
            .header(FUNNEL.0, FUNNEL.1)
            .with_cookies_from(&second_tab)
            .form([("code", code_for(&base_secret))])
            .await
            .assert_invalid_messages(&[("code", "Código inválido.")]);
        assert_nothing_created(&app).await;
    }

    let last_tab = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&first_tab)
        .form(form("tab-b@example.com"))
        .await;
    let last_secret = secret_on_the_page(&app, &last_tab).await;
    let created = app
        .post(format!("{URL}/totp"))
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&last_tab)
        .form([("code", code_for(&last_secret))])
        .await;
    let user = User::query()
        .filter(User::email.eq("tab-b@example.com"))
        .first_or_fail()
        .await?;
    created.assert_authenticated_as(&user);

    Ok(())
}

/// Finding of the breaker agent: the email got an account between the details and the code. The page that follows
/// must say so, not show an empty form.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_an_email_taken_before_the_code_is_said_on_the_form_that_follows(
    app: Application,
) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(form("rafael@example.com"))
        .await;
    let secret = secret_on_the_page(&app, &details).await;
    User::factory()
        .state(|user, _| user.email("rafael@example.com"))
        .create()
        .await?;

    let refused = app
        .post(format!("{URL}/totp"))
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&details)
        .form([("code", code_for(&secret))])
        .await;

    refused.assert_invalid_messages(&[("email", "Este e-mail já tem conta.")]);
    let page = app
        .get(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&refused)
        .await;
    let page = page.assert_inertia();
    page.component("setup/Show");
    page.missing("enrollment");
    page.equals("errors.email", "Este e-mail já tem conta.");

    Ok(())
}

async fn secret_on_the_page(app: &Application, after: &TestResponse) -> String {
    let page = app.get(URL).header(FUNNEL.0, FUNNEL.1).with_cookies_from(after).await;

    page.assert_inertia()
        .prop("enrollment.secret")
        .and_then(Value::as_str)
        .expect("the page shows the enrollment")
        .to_owned()
}

/// Finding of the breaker agent: the browser's back button showed the QR code and the secret of the account that
/// the code had just created. The page with the secret stays encrypted in the history, and the code clears it.
#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_page_with_the_secret_stays_encrypted_in_the_history(
    app: Application,
) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(form("rafael@example.com"))
        .await;

    let page = app
        .get(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&details)
        .await;
    let page = page.assert_inertia();
    page.has("enrollment.secret");
    assert!(
        page.page().encrypt_history,
        "the secret on the page must not stay readable in the history"
    );

    Ok(())
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_the_right_code_clears_the_history_with_the_secret(app: Application) -> laravel::Result<()> {
    SetupToken::factory().token(TOKEN).create().await?;
    let details = app
        .post(URL)
        .header(FUNNEL.0, FUNNEL.1)
        .form(form("rafael@example.com"))
        .await;
    let secret = secret_on_the_page(&app, &details).await;

    app.post(format!("{URL}/totp"))
        .header(FUNNEL.0, FUNNEL.1)
        .with_cookies_from(&details)
        .form([("code", code_for(&secret))])
        .await
        .assert_session_has("inertia.clear_history", true);

    Ok(())
}
