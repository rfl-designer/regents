use laravel::foundation::ApplicationBuilder;
use laravel::http::middleware::TrimStrings;
use laravel::time::ToSpan;
use laravel::{Application, inertia, model};

use crate::actions::approvals::approval_expiry;
use crate::actions::attachments::purge_orphans;
use crate::actions::device_channel::device_presence;
use crate::actions::routines::fire_due;
use crate::features::Features;
use crate::http::middleware::{HandleInertiaRequests, example_middleware, localize};
use crate::models::User;
use crate::routes;
use crate::services::device_hub::DeviceHub;
use crate::services::workspace_stream::WorkspaceStream;

laravel::db::migrations!(fn migrations = "database/migrations");

pub fn configure() -> ApplicationBuilder {
    Application::configure()
        .with_migrations(migrations())
        .with_schema(laravel::db::schema!("database/schema"))
        .with_auth(|auth, _| {
            auth.session::<model::Users<User>>();
        })
        .with_services(|app| {
            app.singleton::<WorkspaceStream, _, _>(async |_| Ok(WorkspaceStream::subscribed().await));
            app.singleton::<DeviceHub, _, _>(async |_| Ok(DeviceHub::default()));
        })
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
            errors.dont_flash(["credential", "value"]);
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
            middleware.web(|web| {
                web.append(inertia::middleware(HandleInertiaRequests))
                    .append(localize)
                    .append(example_middleware);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}
