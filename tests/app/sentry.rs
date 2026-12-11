use laravel::testing::prelude::*;
use sentry::ClientInitGuard;

const TEST_DSN: &str = "http://public@127.0.0.1:9/1";

fn with_sentry_dsn() -> Application {
    app::testing::configure().with_env("SENTRY_DSN", TEST_DSN).create()
}

#[laravel::test]
async fn sentry_stays_off_without_a_dsn(app: Application) {
    let guard = app.resolve::<Option<ClientInitGuard>>().await;

    assert!(guard.is_none());
}

#[laravel::test(app = with_sentry_dsn)]
async fn a_dsn_starts_an_enabled_sentry_client(app: Application) {
    let guard = app.resolve::<Option<ClientInitGuard>>().await;

    assert!(guard.as_ref().is_some_and(|guard| guard.is_enabled()));
}
