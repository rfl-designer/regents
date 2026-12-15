use app::models::{Channel, Member, MemberRole, SetupToken, User, Workspace};
use laravel::testing::prelude::*;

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
