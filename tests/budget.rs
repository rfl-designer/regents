use app::models::{BudgetWindow, window_start};
use laravel::time::Timestamp;

fn at(instant: &str) -> Timestamp {
    instant.parse().expect("a valid instant")
}

fn start(window: BudgetWindow, now: &str, timezone: &str) -> Timestamp {
    window_start(window, at(now), timezone).expect("a valid timezone")
}

const SAO_PAULO: &str = "America/Sao_Paulo";

#[test]
fn the_daily_window_turns_at_local_midnight() {
    // 23:59 of Dec 8 in São Paulo is already Dec 9 in UTC.
    assert_eq!(
        start(BudgetWindow::Daily, "2026-12-09T02:59:59Z", SAO_PAULO),
        at("2026-12-08T03:00:00Z")
    );
    assert_eq!(
        start(BudgetWindow::Daily, "2026-12-09T03:00:00Z", SAO_PAULO),
        at("2026-12-09T03:00:00Z")
    );
}

#[test]
fn the_weekly_window_turns_on_monday_at_local_midnight() {
    let monday = at("2026-12-07T03:00:00Z");
    assert_eq!(start(BudgetWindow::Weekly, "2026-12-09T12:00:00Z", SAO_PAULO), monday);
    // Sunday 23:59 local is still the week of Dec 7; Monday 00:00 local starts the next.
    assert_eq!(start(BudgetWindow::Weekly, "2026-12-14T02:59:59Z", SAO_PAULO), monday);
    assert_eq!(
        start(BudgetWindow::Weekly, "2026-12-14T03:00:00Z", SAO_PAULO),
        at("2026-12-14T03:00:00Z")
    );
    assert_eq!(start(BudgetWindow::Weekly, "2026-12-07T03:00:00Z", SAO_PAULO), monday);
}

#[test]
fn the_monthly_window_turns_on_day_one_at_local_midnight() {
    assert_eq!(
        start(BudgetWindow::Monthly, "2026-12-01T02:59:59Z", SAO_PAULO),
        at("2026-11-01T03:00:00Z")
    );
    assert_eq!(
        start(BudgetWindow::Monthly, "2026-12-01T03:00:00Z", SAO_PAULO),
        at("2026-12-01T03:00:00Z")
    );
    assert_eq!(
        start(BudgetWindow::Monthly, "2026-12-31T23:00:00Z", SAO_PAULO),
        at("2026-12-01T03:00:00Z")
    );
}

#[test]
fn a_window_follows_the_daylight_saving_offset_of_its_own_start() {
    // New York left daylight saving time on Nov 1, 2026: Nov 1 00:00 is EDT, Dec 1 00:00 is EST.
    assert_eq!(
        start(BudgetWindow::Monthly, "2026-11-20T12:00:00Z", "America/New_York"),
        at("2026-11-01T04:00:00Z")
    );
    assert_eq!(
        start(BudgetWindow::Monthly, "2026-12-15T12:00:00Z", "America/New_York"),
        at("2026-12-01T05:00:00Z")
    );
}
