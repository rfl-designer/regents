use laravel::Application;
use laravel::foundation::ApplicationBuilder;

/// Create a fresh application for tests, reading `.env.testing` or `.env` with the overrides below.
pub fn create() -> Application {
    configure().create()
}

pub fn configure() -> ApplicationBuilder {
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
            ("SESSION_DRIVER", "memory"),
            ("SMS_SENDER", "log"),
            ("WORKFLOW_STORE", "memory"),
        ])
        .refresh_database()
}

pub fn without_workspace() -> Application {
    configure().with_envs([("FEATURE_WORKSPACE", "false")]).create()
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
