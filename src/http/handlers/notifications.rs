use laravel::inertia::{self, Page, props};
use serde_json::{Value, json};

use crate::actions::push_notifications::subscriptions_of;
use crate::http::current_member::CurrentMember;
use crate::http::handlers::push_subscriptions::shown;
use crate::http::shell::shell_props;
use crate::models::{User, forever};

/// The notification choices of the `User`. They hold for every `Workspace`; the page sits in the shell of this one.
pub async fn show(current: CurrentMember) -> laravel::Result<Page> {
    let user = &current.user;
    let subscriptions: Vec<_> = subscriptions_of(user.id).await?.iter().map(shown).collect();
    let settings = json!({
        "timezone": user.effective_timezone().await?,
        "hide_preview": user.hide_preview,
        "manual": manual_of(user),
        "schedule": schedule_of(user),
    });

    Ok(inertia::render(
        "notifications/Show",
        props! {
            shell => shell_props(&current).await?,
            settings => settings,
            subscriptions => subscriptions,
        },
    ))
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
