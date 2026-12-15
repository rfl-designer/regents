use laravel::http::Request;
use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use crate::actions::push_notifications::subscriptions_of;
use crate::actions::totp::{self, Enrollment};
use crate::config::services::Tailscale;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::push_subscriptions::shown;
use crate::http::shell::shell_props;
use crate::models::{User, forever};
use crate::support::tailscale::login_of;

/// The notification choices of the `User`. They hold for every `Workspace`; the page sits in the shell of this one.
pub async fn show(current: CurrentMember, request: Request) -> laravel::Result<Page> {
    let user = &current.user;
    let subscriptions: Vec<_> = subscriptions_of(user.id).await?.iter().map(shown).collect();
    let timezone = user.effective_timezone().await?;
    let schedule_until = user
        .do_not_disturb(timezone.clone())
        .recurring_end(laravel::now().timestamp());
    let settings = json!({
        "timezone": timezone,
        "hide_preview": user.hide_preview,
        "locale": user.language(),
        "manual": manual_of(user),
        "schedule": schedule_of(user),
        "schedule_until": schedule_until,
    });
    let login = login_of(&request);
    let tailscale = json!({
        "login": login,
        "linked": user.tailscale_login,
        "vouches": login.is_some() && login == user.tailscale_login,
    });
    // The only prop that carries the secret, and only while the TOTP is `pending`: that page stays encrypted in the
    // browser history, and confirming, cancelling or removing clears the key.
    let (active, enrollment) = totp::state_of(user).await?;
    let secret_on_page = enrollment.is_some();
    let totp = json!({
        "active": active,
        "public_access": laravel::config().section::<Tailscale>().public_access,
        "enrollment": enrollment.map(enrollment_props),
    });

    Ok(inertia::render(
        "notifications/Show",
        props! {
            shell => shell_props(&current).await?,
            settings => settings,
            tailscale => tailscale,
            totp => totp,
            subscriptions => subscriptions,
        },
    )
    .encrypt_history(secret_on_page))
}

fn enrollment_props(enrollment: Enrollment) -> Value {
    json!({ "secret": enrollment.secret, "uri": enrollment.uri, "qr_svg": enrollment.qr_svg })
}

fn manual_of(user: &User) -> Value {
    match user.dnd_until.filter(|until| *until > laravel::now().timestamp()) {
        Some(until) => json!({ "until": until, "forever": until >= forever() }),
        None => Value::Null,
    }
}

fn schedule_of(user: &User) -> Value {
    let (Some(from), Some(to)) = (user.dnd_from, user.dnd_to) else {
        return Value::Null;
    };
    let days: Vec<i32> = (1..=7).filter(|day| user.dnd_days & (1 << (day - 1)) != 0).collect();

    json!({ "from": clock(from), "to": clock(to), "days": days })
}

fn clock(minutes: i32) -> String {
    format!("{:02}:{:02}", minutes / 60, minutes % 60)
}
