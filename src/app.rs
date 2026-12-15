use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::TrimStrings;
use laravel::time::ToSpan;
use laravel::{Application, inertia, model};
use tracing_subscriber::Layer;
use tracing_subscriber::filter::LevelFilter;

use crate::actions::approvals::approval_expiry;
use crate::actions::attachments::purge_orphans;
use crate::actions::device_channel::device_presence;
use crate::actions::devices::close_revoked;
use crate::actions::routines::fire_due;
use crate::config::services::{Sentry, Tailscale};
use crate::features::Features;
use crate::http::middleware::{
    HandleInertiaRequests, example_middleware, guard_funnel, localize, recognize_tailscale_user,
};
use crate::models::User;
use crate::routes;
use crate::services::device_hub::DeviceHub;
use crate::services::workspace_stream::WorkspaceStream;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_logging(|logging, config| {
            if config.section::<Sentry>().dsn().is_some() {
                logging.layer(sentry::integrations::tracing::ErrorLayer::new().with_filter(LevelFilter::ERROR));
            }
        })
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_services(|app| {
            app.singleton::<WorkspaceStream, _, _>(async |_| Ok(WorkspaceStream::subscribed().await));
            app.singleton::<DeviceHub, _, _>(async |_| Ok(DeviceHub::default()));
            app.singleton::<Option<sentry::ClientInitGuard>, _, _>(async |app| {
                let dsn = app
                    .config()
                    .section::<Sentry>()
                    .dsn()
                    .map(str::parse::<sentry::types::Dsn>)
                    .transpose()?;
                Ok(dsn.map(|dsn| sentry::init((dsn, sentry::ClientOptions::new()))))
            });
        })
        .booted(|app| async move { app.resolve::<Option<sentry::ClientInitGuard>>().await.map(drop) })
        .with_ticks(|ticks, _| {
            // The hub starts empty, so the first run takes every `Online` `Device` offline when the server boots.
            ticks
                .every(1.minutes(), device_presence)
                .name("device-presence")
                .immediately()
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), approval_expiry)
                .name("approval-expiry")
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), close_revoked)
                .name("device-revocations")
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), purge_orphans)
                .name("attachment-orphans")
                .when(|host| host.is_server());
            ticks
                .every(15.seconds(), fire_due)
                .name("routine-firings")
                .when(|host| host.is_server());
        })
        // A failed form never flashes a token or a secret back to the session.
        .with_errors(|errors, _| {
            errors.dont_flash(["credential", "value", "code"]);
        })
        .with_routing(|routing, config| {
            if config.section::<Features>().workspace {
                routing.web(routes::web::routes);
            } else {
                routing.web(routes::welcome::routes);
            }
            routing
                .api(routes::api::routes)
                .channels(routes::channels::routes)
                .health("/up");
        })
        .with_middleware(|middleware, config| {
            // Spec 3.2: a Message body is stored exactly as sent.
            if config.section::<Features>().workspace {
                middleware.replace(TrimStrings::except(["body"]));
            }
            // `tailscale serve` is the only proxy, on the loopback of the same network namespace.
            if config.section::<Tailscale>().serve {
                middleware.trust_proxies(["127.0.0.0/8"]);
            }
            // First, so no global middleware answers Funnel before it: CORS answers a preflight on its own.
            middleware.prepend(guard_funnel);
            middleware.web(|web| {
                web.append(recognize_tailscale_user)
                    .append(inertia::middleware(HandleInertiaRequests))
                    .append(localize)
                    .append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
