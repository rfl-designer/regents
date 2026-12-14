use app::models::User;
use laravel::testing::prelude::*;

#[laravel::test]
async fn valid_credentials_log_in_and_redirect_home(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;
    let email = format!("  {}  ", user.email.to_uppercase());

    app.post("/login")
        .form([("email", email.as_str()), ("password", "password")])
        .await
        .assert_redirect_to("/")
        .assert_authenticated_as(&user);

    Ok(())
}

#[laravel::test]
async fn invalid_credentials_show_a_generic_error_and_do_not_log_in(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/login")
        .form([("email", user.email.as_str()), ("password", "wrong-password")])
        .await
        .assert_invalid_messages(&[("email", "E-mail ou senha inválidos.")])
        .assert_guest();

    Ok(())
}

#[laravel::test]
async fn remember_me_sets_the_remember_cookie(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    app.post("/login")
        .form([
            ("email", user.email.as_str()),
            ("password", "password"),
            ("remember", "1"),
        ])
        .await
        .assert_cookie_present("remember_web");

    Ok(())
}

#[laravel::test]
async fn the_sixth_attempt_for_the_same_email_and_ip_is_throttled(app: Application) {
    let attempt = |email: &'static str| {
        app.post("/login")
            .form([("email", email), ("password", "wrong-password")])
    };

    for _ in 0..5 {
        attempt("taylor@example.com").await.assert_invalid(&["email"]);
    }

    attempt("taylor@example.com")
        .await
        .assert_status(429)
        .assert_header_present("retry-after");

    attempt("other@example.com").await.assert_invalid(&["email"]);
}

#[laravel::test(app = app::testing::with_public_access)]
async fn through_funnel_a_forged_first_forwarded_address_does_not_escape_the_limit(app: Application) {
    let attempt = |forwarded_for: &'static str| {
        app.post("/login")
            .header("tailscale-funnel-request", "?1")
            .header("x-forwarded-for", forwarded_for)
            .form([("email", "taylor@example.com"), ("password", "wrong-password")])
    };

    for _ in 0..5 {
        attempt("203.0.113.9, 198.51.100.7").await.assert_invalid(&["email"]);
    }

    attempt("203.0.113.10, 198.51.100.7").await.assert_status(429);
    attempt("203.0.113.9, 198.51.100.8").await.assert_invalid(&["email"]);
}

#[laravel::test]
async fn logging_out_ends_the_session(app: Application) -> laravel::Result<()> {
    let user = User::factory().create().await?;

    let login = app
        .post("/login")
        .form([("email", user.email.as_str()), ("password", "password")])
        .await;
    login.assert_authenticated_as(&user);

    let logout = app.delete("/logout").with_cookies_from(&login).await;
    logout.assert_redirect_to("/login").assert_guest();

    app.get("/")
        .with_cookies_from(&logout)
        .await
        .assert_redirect_to("/login");

    Ok(())
}

#[laravel::test]
async fn guests_are_redirected_to_login(app: Application) {
    app.get("/").await.assert_redirect_to("/login");
}

#[laravel::test(app = app::testing::without_workspace)]
async fn auth_routes_are_hidden_with_the_workspace_flag_off(app: Application) {
    app.get("/").await.assert_ok();
    app.get("/login").await.assert_not_found();
    app.post("/login").await.assert_not_found();
    app.delete("/logout").await.assert_not_found();
}
