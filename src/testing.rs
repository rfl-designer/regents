use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

/// The tests wipe the database they run on (`refresh_database`), so one that does not end in `_test` stops them.
fn refuse_a_database_that_is_not_for_tests() {
    let from_files = || {
        [".env.testing", ".env"].iter().find_map(|name| {
            let text = std::fs::read_to_string(format!("{}/{name}", env!("CARGO_MANIFEST_DIR"))).ok()?;
            text.lines()
                .find_map(|line| line.strip_prefix("DATABASE_URL=").map(str::to_owned))
        })
    };
    let url = std::env::var("DATABASE_URL")
        .ok()
        .or_else(from_files)
        .unwrap_or_default();
    let name = url.rsplit('/').next().unwrap_or("").split('?').next().unwrap_or("");

    assert!(
        name.ends_with("_test"),
        "the tests refuse the database `{name}`: they wipe it. Run them with DATABASE_URL=postgres://postgres@127.0.0.1/<name>_test"
    );
}

pub fn configure() -> ApplicationBuilder {
    refuse_a_database_that_is_not_for_tests();

    crate::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([
            ("APP_ENV", "testing"),
            ("APP_DEBUG", "true"),
            ("BCRYPT_ROUNDS", "4"),
            ("BROADCAST_CONNECTION", "discard"),
            ("CACHE_STORE", "memory"),
            ("FEATURE_STORE", "memory"),
            ("FEATURE_CHANNEL_MUTE", "true"),
            ("FEATURE_DND_SUMMARY", "true"),
            ("FEATURE_PUSH_ACTIONS", "true"),
            ("FEATURE_WORKSPACE", "true"),
            ("INERTIA_SSR", "false"),
            ("MAIL_MAILER", "log"),
            ("OTEL_SDK_DISABLED", "true"),
            ("QUEUE_CONNECTION", "sync"),
            ("SEARCH_ENGINE", "database"),
            ("SENTRY_DSN", ""),
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}

pub fn without_workspace() -> Application {
    configure().with_envs([("FEATURE_WORKSPACE", "false")]).create()
}

/// Every request is read as if `tailscale serve` had sent it.
pub fn behind_tailscale() -> Application {
    configure().with_envs([("TAILSCALE_SERVE", "true")]).create()
}

/// The `database` driver of the instance: ending the sessions of a `User` deletes their rows.
pub fn with_database_sessions() -> Application {
    configure()
        .with_envs([("SESSION_DRIVER", "database"), ("TAILSCALE_SERVE", "true")])
        .create()
}

/// Every request comes through `tailscale serve`, and the host switched PublicAccess on.
pub fn with_public_access() -> Application {
    configure()
        .with_envs([("TAILSCALE_SERVE", "true"), ("REGENTS_PUBLIC_ACCESS", "true")])
        .create()
}

pub fn without_push_actions() -> Application {
    configure().with_envs([("FEATURE_PUSH_ACTIONS", "false")]).create()
}

pub fn without_channel_mute() -> Application {
    configure().with_envs([("FEATURE_CHANNEL_MUTE", "false")]).create()
}

pub fn without_dnd_summary() -> Application {
    configure().with_envs([("FEATURE_DND_SUMMARY", "false")]).create()
}

pub fn without_run_copy() -> Application {
    configure().with_envs([("FEATURE_RUN_COPY", "false")]).create()
}

pub fn without_run_totals() -> Application {
    configure().with_envs([("FEATURE_RUN_TOTALS", "false")]).create()
}

pub fn without_audit_links() -> Application {
    configure().with_envs([("FEATURE_AUDIT_LINKS", "false")]).create()
}

/// The installer ran on a machine named `vps-do-regents`.
pub fn installed_on_a_vps() -> Application {
    configure().with_envs([("REGENTS_HOST", "vps-do-regents")]).create()
}
