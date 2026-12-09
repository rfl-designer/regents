use laravel::time::{Timestamp, ToSpan, Weekday, ZonedDateTime};
use serde::{Deserialize, Serialize};

/// The calendar window a `Budget` counts in, in the timezone of the `Workspace`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, laravel::Enum)]
#[serde(rename_all = "snake_case")]
pub enum BudgetWindow {
    Daily,
    Weekly,
    Monthly,
}

/// Which `Budget` a count went over: the one of the `Agent` or the one of its `DeviceGrant`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BudgetScope {
    Agent,
    DeviceGrant,
}

/// A `Budget` at its ceiling: what the footer of a cut `Run` and the notice of a blocked trigger say.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Exhaustion {
    pub scope: BudgetScope,
    pub window: BudgetWindow,
    pub used: i64,
    pub limit: i64,
    /// When the window turns and the count starts again.
    pub resets_at: Timestamp,
    /// The `Workspace` zone the window turns in, so `resets_at` reads the same for every viewer.
    #[serde(default)]
    pub timezone: String,
}

/// What a `Budget` shows: the consumption of the current window against the ceiling.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetUsage {
    pub used: i64,
    pub limit: i64,
    pub window: BudgetWindow,
    /// When the window turns and the count starts again.
    pub resets_at: Timestamp,
    /// The turn in words, in the timezone of the `Workspace`: "às 00:00", or "em 14/12 às 00:00" past a day.
    pub resets_when: String,
}

/// The instant the window that holds `now` began: local midnight of today, of the last Monday or of day 1.
pub fn window_start(window: BudgetWindow, now: Timestamp, timezone: &str) -> laravel::Result<Timestamp> {
    Ok(local_start(window, now, timezone)?.timestamp())
}

/// The instant the window that holds `now` ends, which is the start of the next one.
pub fn window_end(window: BudgetWindow, now: Timestamp, timezone: &str) -> laravel::Result<Timestamp> {
    let start = local_start(window, now, timezone)?;
    let end = match window {
        BudgetWindow::Daily => start.checked_add(1.days())?,
        BudgetWindow::Weekly => start.checked_add(7.days())?,
        BudgetWindow::Monthly => start.checked_add(1.months())?,
    };

    Ok(end.timestamp())
}

fn local_start(window: BudgetWindow, now: Timestamp, timezone: &str) -> laravel::Result<ZonedDateTime> {
    let local = now.in_tz(timezone)?;
    let day = local.start_of_day()?;

    Ok(match window {
        BudgetWindow::Daily => day,
        BudgetWindow::Weekly => {
            let since_monday = i64::from(local.weekday().since(Weekday::Monday));
            day.checked_sub(since_monday.days())?
        }
        BudgetWindow::Monthly => local.first_of_month()?.start_of_day()?,
    })
}
