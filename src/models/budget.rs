use laravel::time::{Timestamp, ToSpan, Weekday};
use serde::{Deserialize, Serialize};

/// The calendar window a `Budget` counts in, in the timezone of the `Workspace`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum BudgetWindow {
    Daily,
    Weekly,
    Monthly,
}

/// The instant the window that holds `now` began: local midnight of today, of the last Monday or of day 1.
pub fn window_start(window: BudgetWindow, now: Timestamp, timezone: &str) -> laravel::Result<Timestamp> {
    let local = now.in_tz(timezone)?;
    let day = local.start_of_day()?;
    let start = match window {
        BudgetWindow::Daily => day,
        BudgetWindow::Weekly => {
            let since_monday = i64::from(local.weekday().since(Weekday::Monday));
            day.checked_sub(since_monday.days())?
        }
        BudgetWindow::Monthly => local.first_of_month()?.start_of_day()?,
    };

    Ok(start.timestamp())
}
