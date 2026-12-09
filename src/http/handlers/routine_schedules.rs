use laravel::prelude::*;
use laravel::time::Timestamp;
use serde_json::{Value, json};

use crate::actions::routines::{schedule_words, upcoming, validate_cron};
use crate::http::current_member::CurrentMember;

const PREVIEWED_HOURS: usize = 3;

#[laravel::query]
pub struct ScheduleQuery {
    pub cron: Option<String>,
}

/// The next hours of a cron in the timezone of the `Workspace`, for the form to show while the person types, or why the
/// cron is refused. A refusal is an answer, not an error: the form shows it and keeps asking.
pub async fn show(current: CurrentMember, Query(query): Query<ScheduleQuery>) -> laravel::Result<Json<Value>> {
    let cron = query.cron.unwrap_or_default();
    let (timezone, now) = (current.workspace.timezone.as_str(), laravel::now().timestamp());
    let hours: Result<Vec<Timestamp>, _> =
        validate_cron(cron.trim(), timezone, now).and_then(|()| upcoming(cron.trim(), timezone, now, PREVIEWED_HOURS));

    Ok(Json(match hours {
        Ok(hours) => json!({ "schedule": schedule_words(cron.trim()), "upcoming": hours, "error": null }),
        Err(error) => json!({ "schedule": cron.trim(), "upcoming": [], "error": error.to_string() }),
    }))
}
