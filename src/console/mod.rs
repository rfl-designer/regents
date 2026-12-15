mod dev;
mod inspire;
mod setup_link;
mod status;
mod users;

use laravel::event::Event;
use laravel::schedule::{self, Schedule, TaskResult};

#[schedule::tasks]
fn schedule(schedule: &mut Schedule) {
    schedule.command("inspire").hourly();
    // The script ships with the Docker image, which is how a production instance runs.
    schedule
        .exec("regents-backup")
        .args(["daily"])
        .daily_at("03:00")
        .without_overlapping()
        .environments(["production"])
        .on_failure(async |result: Event<TaskResult>| {
            tracing::error!(error = ?result.error, "the daily backup failed");
        });
}
