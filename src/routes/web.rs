use laravel::auth::Authenticate;
use laravel::http::middleware::LimitUploads;
use laravel::prelude::*;

use crate::http::handlers::attachments;
use crate::http::handlers::interactive_plans;
use crate::http::handlers::messages;
use crate::http::handlers::run_retries;
use crate::http::handlers::{
    agent_archives, agent_budgets, agent_runs, agent_secrets, agent_sessions, agent_tools, agents, approval_decisions,
    audit_events, channel_agents, channel_notification_levels, channel_participants, channel_participations,
    channel_roots, channel_runs, channels, device_approvals, device_audit_events, device_grant_budgets, device_grants,
    device_installers, device_runs, devices, direct_messages, home, inventory_checks, maestro_bindings, members,
    memberships, service_workers, sessions, streams, thread_replies, two_factor_challenges, workspace_timezones,
    workspaces,
};
use crate::http::handlers::{
    agent_instruction_defaults, agent_instructions, agent_memories, agent_memory_restorations, agent_memory_revisions,
    wiki_links, wiki_page_restorations, wiki_pages, wiki_previews,
};
use crate::http::handlers::{board_lines, boards, columns, task_moves, task_pauses, task_reviews, tasks};
use crate::http::handlers::{do_not_disturb, do_not_disturb_schedules, notification_settings, notifications};
use crate::http::handlers::{invitation_acceptances, invitation_totps, invitations};
use crate::http::handlers::{mcp_server_checks, mcp_server_tools, mcp_servers};
use crate::http::handlers::{
    onboardings, pairing_requests, passwords, tailscale_links, user_totp_enrollments, user_totps,
};
use crate::http::handlers::{plan_closings, plan_documents, plan_doubts, plan_drafts, plan_rounds};
use crate::http::handlers::{push_keys, push_subscriptions, read_markers, unread_marks};
use crate::http::handlers::{routine_firings, routine_pauses, routine_schedules, routines, searches};
use crate::http::handlers::{setup, setup_totps, totp_resets};
use crate::http::middleware::require_verified_session;

pub fn routes(route: &mut Router) {
    route.get("/sw.js", service_workers::show);
    route.get("/device/install.sh", device_installers::show);
    route.get("/login", sessions::create);
    route.post("/login", sessions::store);
    route.get("/two-factor", two_factor_challenges::create);
    route.post("/two-factor", two_factor_challenges::store);
    route.get("/setup/{token}", setup::show);
    route.post("/setup/{token}", setup::store);
    route.post("/setup/{token}/totp", setup_totps::store);
    route.get("/totp-reset/{token}", totp_resets::show);
    route.post("/totp-reset/{token}", totp_resets::store);
    route.post("/totp-reset/{token}/confirm", totp_resets::update);
    route.get("/invitations/{token}", invitation_acceptances::show);
    route.post("/invitations/{token}", invitation_acceptances::store);
    route.post("/invitations/{token}/totp", invitation_totps::store);

    route
        .middleware((Authenticate, require_verified_session))
        .group(|route| {
            route.get("/", home::show);
            route.delete("/logout", sessions::destroy);

            route.get("/devices/pair", device_approvals::create);
            route.get("/devices/pair/{code}", device_approvals::show);
            route.post("/devices/pair/{code}", device_approvals::store);

            route.get("/pairing-requests/{code}", pairing_requests::show);
            route.put("/pairing-requests/{code}", pairing_requests::update);

            route.put("/notification-settings", notification_settings::update);
            route.put("/password", passwords::update);
            route.post("/totp", user_totps::store);
            route.put("/totp", user_totps::update);
            route.delete("/totp", user_totps::destroy);
            route.delete("/totp/enrollment", user_totp_enrollments::destroy);
            route.post("/tailscale-link", tailscale_links::store);
            route.delete("/tailscale-link", tailscale_links::destroy);
            route.put("/do-not-disturb", do_not_disturb::update);
            route.delete("/do-not-disturb", do_not_disturb::destroy);
            route.put("/do-not-disturb/schedule", do_not_disturb_schedules::update);
            route.delete("/do-not-disturb/schedule", do_not_disturb_schedules::destroy);
            route.get("/push/key", push_keys::show);
            route.get("/push/subscriptions", push_subscriptions::index);
            route.post("/push/subscriptions", push_subscriptions::store);
            route.delete("/push/subscriptions/{subscription}", push_subscriptions::destroy);

            route.get("/workspaces/create", workspaces::create);
            route.post("/workspaces", workspaces::store);
            route.get("/workspaces/{workspace}", workspaces::show);
            route.get("/workspaces/{workspace}/stream", streams::show);
            route.put("/workspaces/{workspace}/timezone", workspace_timezones::update);
            route.get("/workspaces/{workspace}/membership", memberships::show);
            route.get("/workspaces/{workspace}/notifications", notifications::show);
            route.get("/workspaces/{workspace}/members", members::index);
            route.get("/workspaces/{workspace}/audit-events", audit_events::index);
            route.put("/workspaces/{workspace}/members/{member}", members::update);
            route.delete("/workspaces/{workspace}/members/{member}", members::destroy);
            route.get("/workspaces/{workspace}/invitations", invitations::index);
            route.post("/workspaces/{workspace}/invitations", invitations::store);
            route.delete("/workspaces/{workspace}/invitations/{invitation}", invitations::destroy);
            route.get("/workspaces/{workspace}/devices", devices::index);
            route.get("/workspaces/{workspace}/devices/{device}", devices::show);
            route.get("/workspaces/{workspace}/devices/{device}/runs", device_runs::index);
            route.get(
                "/workspaces/{workspace}/devices/{device}/audit-events",
                device_audit_events::index,
            );
            route.put("/workspaces/{workspace}/devices/{device}", devices::update);
            route.delete("/workspaces/{workspace}/devices/{device}", devices::destroy);
            route.post("/workspaces/{workspace}/devices/{device}/grants", device_grants::store);
            route.put(
                "/workspaces/{workspace}/devices/{device}/grants/{grant}",
                device_grants::update,
            );
            route.put(
                "/workspaces/{workspace}/devices/{device}/grants/{grant}/budget",
                device_grant_budgets::update,
            );
            route.delete(
                "/workspaces/{workspace}/devices/{device}/grants/{grant}",
                device_grants::destroy,
            );
            route.put("/workspaces/{workspace}/onboarding", onboardings::update);
            route.delete("/workspaces/{workspace}/onboarding", onboardings::destroy);
            route.get("/workspaces/{workspace}/agents/create", agents::create);
            route.post("/workspaces/{workspace}/agents", agents::store);
            route.get("/workspaces/{workspace}/agents/{agent}", agents::show);
            route.put("/workspaces/{workspace}/agents/{agent}", agents::update);
            route.put("/workspaces/{workspace}/agents/{agent}/budget", agent_budgets::update);
            route.post("/workspaces/{workspace}/agents/{agent}/archive", agent_archives::store);
            route.put(
                "/workspaces/{workspace}/agents/{agent}/binding",
                maestro_bindings::store,
            );
            route.get("/workspaces/{workspace}/agents/{agent}/runs", agent_runs::index);
            route.delete("/workspaces/{workspace}/agents/{agent}/runs", agent_runs::destroy);
            route.put("/workspaces/{workspace}/agents/{agent}/tools", agent_tools::update);
            route.put(
                "/workspaces/{workspace}/agents/{agent}/instructions",
                agent_instructions::update,
            );
            route.post(
                "/workspaces/{workspace}/agents/{agent}/instructions/default",
                agent_instruction_defaults::store,
            );
            route.put("/workspaces/{workspace}/agents/{agent}/memory", agent_memories::update);
            route.post(
                "/workspaces/{workspace}/agents/{agent}/memory/restorations",
                agent_memory_restorations::store,
            );
            route.get(
                "/workspaces/{workspace}/agents/{agent}/memory/revisions/{revision}",
                agent_memory_revisions::show,
            );
            route.post("/workspaces/{workspace}/agents/{agent}/secrets", agent_secrets::store);
            route.delete(
                "/workspaces/{workspace}/agents/{agent}/secrets/{secret}",
                agent_secrets::destroy,
            );
            route.get("/workspaces/{workspace}/mcp-servers", mcp_servers::index);
            route.post("/workspaces/{workspace}/mcp-servers", mcp_servers::store);
            route.put("/workspaces/{workspace}/mcp-servers/{server}", mcp_servers::update);
            route.delete("/workspaces/{workspace}/mcp-servers/{server}", mcp_servers::destroy);
            route.post(
                "/workspaces/{workspace}/mcp-servers/{server}/check",
                mcp_server_checks::store,
            );
            route.put(
                "/workspaces/{workspace}/mcp-servers/{server}/tool",
                mcp_server_tools::update,
            );
            route.post(
                "/workspaces/{workspace}/device-grants/{grant}/inventory",
                inventory_checks::store,
            );
            route.post(
                "/workspaces/{workspace}/approvals/{approval}/decision",
                approval_decisions::store,
            );
            route.get(
                "/workspaces/{workspace}/direct-messages/create",
                direct_messages::create,
            );
            route.post("/workspaces/{workspace}/direct-messages", direct_messages::store);
            route.get("/workspaces/{workspace}/channels", channels::index);
            route.post("/workspaces/{workspace}/channels", channels::store);
            route.get("/workspaces/{workspace}/channels/{channel}", channels::show);
            route.post(
                "/workspaces/{workspace}/channels/{channel}/participation",
                channel_participations::store,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/participation",
                channel_participations::destroy,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/participants",
                channel_participants::store,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/agents",
                channel_agents::store,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/agents/{agent}",
                channel_agents::destroy,
            );
            route.put(
                "/workspaces/{workspace}/channels/{channel}/roots/{device}",
                channel_roots::update,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/roots/{device}",
                channel_roots::destroy,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/agents/{agent}/session",
                agent_sessions::destroy,
            );
            route.get(
                "/workspaces/{workspace}/channels/{channel}/runs/{run}",
                channel_runs::show,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/runs/{run}",
                channel_runs::destroy,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/runs/{run}/retries",
                run_retries::store,
            );
            route.post("/workspaces/{workspace}/channels/{channel}/board", boards::store);
            route.put("/workspaces/{workspace}/channels/{channel}/board", boards::update);
            route.post(
                "/workspaces/{workspace}/channels/{channel}/board/line",
                board_lines::store,
            );
            route.post("/workspaces/{workspace}/channels/{channel}/columns", columns::store);
            route.put(
                "/workspaces/{workspace}/channels/{channel}/columns/{column}",
                columns::update,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/columns/{column}",
                columns::destroy,
            );
            route.post("/workspaces/{workspace}/channels/{channel}/tasks", tasks::store);
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/moves",
                task_moves::store,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/reviews",
                task_reviews::store,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/pause",
                task_pauses::store,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/pause",
                task_pauses::destroy,
            );
            route.get(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan",
                interactive_plans::show,
            );
            route.put(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan",
                interactive_plans::update,
            );
            route.put(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/nodes/{node}/draft",
                plan_drafts::update,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/nodes/{node}/draft",
                plan_drafts::destroy,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/nodes/{node}/doubts",
                plan_doubts::store,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/rounds",
                plan_rounds::store,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/closing",
                plan_closings::store,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/closing",
                plan_closings::destroy,
            );
            route.post(
                "/workspaces/{workspace}/channels/{channel}/tasks/{task}/plan/document",
                plan_documents::store,
            );
            route.get("/workspaces/{workspace}/channels/{channel}/messages", messages::index);
            route.post("/workspaces/{workspace}/channels/{channel}/messages", messages::store);
            route.patch(
                "/workspaces/{workspace}/channels/{channel}/messages/{message}",
                messages::update,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/messages/{message}",
                messages::destroy,
            );
            // A file may be 25 MB; the rest of the form takes the other megabyte.
            route
                .post(
                    "/workspaces/{workspace}/channels/{channel}/attachments",
                    attachments::store,
                )
                .middleware(LimitUploads::megabytes(26));
            route.get(
                "/workspaces/{workspace}/channels/{channel}/attachments",
                attachments::index,
            );
            route.get("/workspaces/{workspace}/attachments/{attachment}", attachments::show);
            route.post(
                "/workspaces/{workspace}/channels/{channel}/messages/{message}/replies",
                thread_replies::store,
            );
            route.put(
                "/workspaces/{workspace}/channels/{channel}/read-marker",
                read_markers::update,
            );
            route.post("/workspaces/{workspace}/channels/{channel}/unread", unread_marks::store);
            route.put(
                "/workspaces/{workspace}/channels/{channel}/notification-level",
                channel_notification_levels::update,
            );
            route.delete(
                "/workspaces/{workspace}/channels/{channel}/notification-level",
                channel_notification_levels::destroy,
            );
            route.get("/workspaces/{workspace}/routines", routines::index);
            route.post("/workspaces/{workspace}/routines", routines::store);
            route.get("/workspaces/{workspace}/routines/schedule", routine_schedules::show);
            route.get("/workspaces/{workspace}/routines/{routine}", routines::show);
            route.put("/workspaces/{workspace}/routines/{routine}", routines::update);
            route.delete("/workspaces/{workspace}/routines/{routine}", routines::destroy);
            route.post(
                "/workspaces/{workspace}/routines/{routine}/pause",
                routine_pauses::store,
            );
            route.delete(
                "/workspaces/{workspace}/routines/{routine}/pause",
                routine_pauses::destroy,
            );
            route.post(
                "/workspaces/{workspace}/routines/{routine}/firings",
                routine_firings::store,
            );
            route.get("/workspaces/{workspace}/search", searches::index);
            route.get("/workspaces/{workspace}/wiki", wiki_pages::index);
            route.get("/workspaces/{workspace}/wiki/create", wiki_pages::create);
            route.get("/workspaces/{workspace}/wiki/links", wiki_links::show);
            route.post("/workspaces/{workspace}/wiki/previews", wiki_previews::store);
            route.post("/workspaces/{workspace}/wiki", wiki_pages::store);
            route.get("/workspaces/{workspace}/wiki/{page}", wiki_pages::show);
            route.get("/workspaces/{workspace}/wiki/{page}/edit", wiki_pages::edit);
            route.put("/workspaces/{workspace}/wiki/{page}", wiki_pages::update);
            route.delete("/workspaces/{workspace}/wiki/{page}", wiki_pages::destroy);
            route.post(
                "/workspaces/{workspace}/wiki/{page}/restorations",
                wiki_page_restorations::store,
            );
        });

    route.fallback(async || laravel::abort(404));
}
