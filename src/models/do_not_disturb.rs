use laravel::time::{Timestamp, ToSpan};

/// Seconds from the epoch to 9999-01-01: a manual period that ends only when the `User` turns it off.
const FOREVER: i64 = 253_370_764_800;

/// How far back a summary looks for the period that ended.
const LOOKBACK_HOURS: i64 = 24;

/// The days of the week, Monday the lowest bit, as the `User` marks them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Weekdays(pub u8);

/// A daily period in the local time of the `User`: it starts at `from` and ends at `to`, minutes after midnight. When
/// `to` is not after `from` the period crosses midnight and belongs to the day it starts on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Recurring {
    pub from: i32,
    pub to: i32,
    pub days: Weekdays,
}

/// Whether a `User` takes no push at an instant: a manual period or a recurring one, whichever holds. Nothing gets
/// through it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DoNotDisturb {
    pub manual_until: Option<Timestamp>,
    pub recurring: Option<Recurring>,
    pub timezone: String,
}

/// A period that already ended. `from` is none when only the end is known: a manual period keeps no start.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndedPeriod {
    pub from: Option<Timestamp>,
    pub to: Timestamp,
}

#[derive(Clone, Copy)]
struct Window {
    from: Timestamp,
    to: Timestamp,
}

pub fn forever() -> Timestamp {
    Timestamp::from_second(FOREVER).expect("9999-01-01 is a valid instant")
}

impl Weekdays {
    fn has(self, day: i8) -> bool {
        self.0 & (1 << (day - 1)) != 0
    }
}

impl DoNotDisturb {
    pub fn holds(&self, at: Timestamp) -> bool {
        self.manual_until.is_some_and(|until| at < until)
            || self.recurring.is_some_and(|period| self.recurs(period, at))
    }

    // An unknown zone reads as UTC: a wrong hour is better than a push through the period.
    fn recurs(&self, period: Recurring, at: Timestamp) -> bool {
        let Ok(local) = at.in_tz(&self.timezone).or_else(|_| at.in_tz("UTC")) else {
            return false;
        };
        let minute = i32::from(local.hour()) * 60 + i32::from(local.minute());
        let today = local.weekday().to_monday_one_offset();
        let yesterday = (today + 5) % 7 + 1;
        let Recurring { from, to, days } = period;

        match from < to {
            true => days.has(today) && (from..to).contains(&minute),
            false => (days.has(today) && minute >= from) || (days.has(yesterday) && minute < to),
        }
    }

    /// The period that ended last in the 24 hours before `now`, or none when a period holds now. A manual period that
    /// reaches the recurring window joins it.
    pub fn last_ended(&self, now: Timestamp) -> Option<EndedPeriod> {
        if self.holds(now) {
            return None;
        }
        let since = now - LOOKBACK_HOURS.hours();
        let manual = self.manual_until.filter(|until| (since..=now).contains(until));
        let window = self.recurring.and_then(|period| self.last_window(period, now, since));

        match (manual, window) {
            (Some(until), Some(window)) if until >= window.from => Some(EndedPeriod {
                from: Some(window.from),
                to: until.max(window.to),
            }),
            (Some(until), None) => Some(EndedPeriod { from: None, to: until }),
            (_, Some(window)) => Some(EndedPeriod {
                from: Some(window.from),
                to: window.to,
            }),
            (None, None) => None,
        }
    }

    /// The latest window of `period` that ended in `(since, now]`. A window belongs to the day it starts on, so the
    /// days to look at are today and the two before.
    fn last_window(&self, period: Recurring, now: Timestamp, since: Timestamp) -> Option<Window> {
        let zone = if now.in_tz(&self.timezone).is_ok() {
            &self.timezone
        } else {
            "UTC"
        };
        let local = now.in_tz(zone).ok()?;
        let Recurring { from, to, days } = period;
        let mut day = local.date();
        let mut latest: Option<Window> = None;

        for _ in 0..3 {
            if days.has(day.weekday().to_monday_one_offset()) {
                let end_day = if from < to { day } else { day.tomorrow().ok()? };
                let start = day.at((from / 60) as i8, (from % 60) as i8, 0, 0).in_tz(zone).ok()?;
                let end = end_day.at((to / 60) as i8, (to % 60) as i8, 0, 0).in_tz(zone).ok()?;
                let window = Window {
                    from: start.timestamp(),
                    to: end.timestamp(),
                };
                if window.to <= now && window.to > since && latest.is_none_or(|known| window.to > known.to) {
                    latest = Some(window);
                }
            }
            day = day.yesterday().ok()?;
        }

        latest
    }

    /// When the recurring window that holds at `now` ends: the next `to` on the local clock. None when none holds.
    pub fn recurring_end(&self, now: Timestamp) -> Option<Timestamp> {
        let period = self.recurring.filter(|period| self.recurs(*period, now))?;
        let zone = if now.in_tz(&self.timezone).is_ok() {
            &self.timezone
        } else {
            "UTC"
        };
        let today = now.in_tz(zone).ok()?.date();
        let end_on = |day: laravel::time::civil::Date| {
            day.at((period.to / 60) as i8, (period.to % 60) as i8, 0, 0)
                .in_tz(zone)
                .ok()
                .map(|end| end.timestamp())
        };
        let end = end_on(today)?;

        if end > now {
            Some(end)
        } else {
            end_on(today.tomorrow().ok()?)
        }
    }

    pub fn is_forever(&self) -> bool {
        self.manual_until.is_some_and(|until| until >= forever())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NEW_YORK: &str = "America/New_York";

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    fn rule(recurring: Option<Recurring>, manual_until: Option<&str>, timezone: &str) -> DoNotDisturb {
        DoNotDisturb {
            manual_until: manual_until.map(at),
            recurring,
            timezone: timezone.to_owned(),
        }
    }

    const WEEKDAYS: Weekdays = Weekdays(0b001_1111);
    const FRIDAY: Weekdays = Weekdays(0b001_0000);

    fn night(days: Weekdays) -> Option<Recurring> {
        Some(Recurring {
            from: 22 * 60,
            to: 7 * 60,
            days,
        })
    }

    #[test]
    fn the_recurring_end_is_the_next_local_end_of_the_window_that_holds() {
        let rule = rule(night(FRIDAY), None, NEW_YORK);

        assert_eq!(
            rule.recurring_end(at("2026-12-12T04:00:00Z")),
            Some(at("2026-12-12T12:00:00Z"))
        );
        assert_eq!(
            rule.recurring_end(at("2026-12-12T08:00:00Z")),
            Some(at("2026-12-12T12:00:00Z"))
        );
        assert_eq!(rule.recurring_end(at("2026-12-12T13:00:00Z")), None);
    }

    #[test]
    fn nothing_is_set_nothing_holds() {
        assert!(!rule(None, None, "UTC").holds(at("2026-12-09T12:00:00Z")));
    }

    #[test]
    fn a_manual_period_holds_until_its_instant_and_not_at_it() {
        let rule = rule(None, Some("2026-12-09T13:00:00Z"), "UTC");

        assert!(rule.holds(at("2026-12-09T12:59:59Z")));
        assert!(!rule.holds(at("2026-12-09T13:00:00Z")));
    }

    #[test]
    fn a_period_without_end_holds_for_years_and_says_so() {
        let rule = DoNotDisturb {
            manual_until: Some(forever()),
            recurring: None,
            timezone: "UTC".to_owned(),
        };

        assert!(rule.holds(at("2040-01-01T00:00:00Z")));
        assert!(rule.is_forever());
        assert!(!self::rule(None, Some("2026-12-09T13:00:00Z"), "UTC").is_forever());
    }

    #[test]
    fn a_recurring_period_that_crosses_midnight_belongs_to_the_day_it_starts() {
        // Friday 2026-12-11 22:00 until Saturday 07:00, in São Paulo (UTC-3).
        let rule = rule(night(FRIDAY), None, "America/Sao_Paulo");

        assert!(!rule.holds(at("2026-12-11T00:59:00Z")), "Thursday 21:59");
        assert!(!rule.holds(at("2026-12-11T20:00:00Z")), "Friday 17:00");
        assert!(rule.holds(at("2026-12-12T01:00:00Z")), "Friday 22:00");
        assert!(
            rule.holds(at("2026-12-12T03:00:00Z")),
            "Saturday 00:00, right after midnight"
        );
        assert!(rule.holds(at("2026-12-12T09:59:00Z")), "Saturday 06:59");
        assert!(!rule.holds(at("2026-12-12T10:00:00Z")), "Saturday 07:00");
        assert!(!rule.holds(at("2026-12-12T20:00:00Z")), "Saturday 17:00");
    }

    #[test]
    fn the_early_hours_of_a_marked_day_do_not_hold_when_the_day_before_is_not_marked() {
        // Monday-Friday 22:00-07:00: Saturday 03:00 holds (Friday began it); Monday 03:00 does not (Sunday is off).
        let rule = rule(night(WEEKDAYS), None, "UTC");

        assert!(
            rule.holds(at("2026-12-12T03:00:00Z")),
            "Saturday 03:00 belongs to Friday"
        );
        assert!(
            !rule.holds(at("2026-12-13T03:00:00Z")),
            "Sunday 03:00 belongs to Saturday, off"
        );
        assert!(
            !rule.holds(at("2026-12-14T03:00:00Z")),
            "Monday 03:00 belongs to Sunday, off"
        );
        assert!(
            !rule.holds(at("2026-12-12T23:00:00Z")),
            "Saturday 23:00 starts a period on a day off"
        );
        assert!(
            rule.holds(at("2026-12-14T23:00:00Z")),
            "Monday 23:00 starts a marked day"
        );
    }

    #[test]
    fn a_same_day_period_holds_between_its_hours_on_marked_days_only() {
        let lunch = Some(Recurring {
            from: 12 * 60,
            to: 14 * 60,
            days: FRIDAY,
        });
        let rule = rule(lunch, None, "UTC");

        assert!(rule.holds(at("2026-12-11T12:00:00Z")));
        assert!(!rule.holds(at("2026-12-11T14:00:00Z")));
        assert!(!rule.holds(at("2026-12-10T13:00:00Z")), "Thursday is not marked");
    }

    #[test]
    fn a_period_with_no_day_marked_never_holds() {
        assert!(!rule(night(Weekdays(0)), None, "UTC").holds(at("2026-12-12T03:00:00Z")));
    }

    #[test]
    fn the_spring_forward_night_ends_at_07_local_and_not_at_07_by_the_winter_offset() {
        // 2026-03-07 is Saturday. The clocks of New York jump at 02:00 on Sunday 2026-03-08: UTC-5 becomes UTC-4.
        let saturday_night = Some(Recurring {
            from: 22 * 60,
            to: 7 * 60,
            days: Weekdays(0b010_0000),
        });
        let rule = rule(saturday_night, None, NEW_YORK);

        assert!(rule.holds(at("2026-03-08T06:59:00Z")), "01:59 EST, before the jump");
        assert!(
            rule.holds(at("2026-03-08T07:00:00Z")),
            "03:00 EDT, the hour that skipped"
        );
        assert!(rule.holds(at("2026-03-08T10:59:00Z")), "06:59 EDT");
        assert!(
            !rule.holds(at("2026-03-08T11:00:00Z")),
            "07:00 EDT; the winter offset would say 06:00"
        );
    }

    #[test]
    fn the_fall_back_night_ends_at_07_local_after_the_repeated_hour() {
        // The clocks of New York return at 02:00 on Sunday 2026-11-01: UTC-4 becomes UTC-5.
        let saturday_night = Some(Recurring {
            from: 22 * 60,
            to: 7 * 60,
            days: Weekdays(0b010_0000),
        });
        let rule = rule(saturday_night, None, NEW_YORK);

        assert!(rule.holds(at("2026-11-01T05:30:00Z")), "01:30 EDT, first pass");
        assert!(rule.holds(at("2026-11-01T06:30:00Z")), "01:30 EST, second pass");
        assert!(rule.holds(at("2026-11-01T11:59:00Z")), "06:59 EST");
        assert!(
            !rule.holds(at("2026-11-01T12:00:00Z")),
            "07:00 EST; the summer offset would say 08:00"
        );
    }

    #[test]
    fn the_manual_period_wins_after_the_recurring_one_has_ended() {
        // Friday night period ended at Saturday 07:00 UTC; the manual one runs to 09:00.
        let rule = rule(night(FRIDAY), Some("2026-12-12T09:00:00Z"), "UTC");

        assert!(rule.holds(at("2026-12-12T08:00:00Z")), "the manual period holds alone");
        assert!(!rule.holds(at("2026-12-12T09:00:00Z")));
    }

    #[test]
    fn the_recurring_period_holds_while_the_manual_one_is_over() {
        let rule = rule(night(FRIDAY), Some("2026-12-11T20:00:00Z"), "UTC");

        assert!(rule.holds(at("2026-12-11T23:00:00Z")));
    }

    #[test]
    fn an_unknown_timezone_reads_as_utc_and_never_panics() {
        let rule = rule(night(FRIDAY), None, "Mars/Olympus");

        assert!(rule.holds(at("2026-12-11T23:00:00Z")));
        assert!(!rule.holds(at("2026-12-11T12:00:00Z")));
    }

    fn ended(from: Option<&str>, to: &str) -> Option<EndedPeriod> {
        Some(EndedPeriod {
            from: from.map(at),
            to: at(to),
        })
    }

    #[test]
    fn a_manual_period_that_ended_leaves_only_its_end() {
        let rule = rule(None, Some("2026-12-09T08:00:00Z"), "UTC");

        assert_eq!(
            rule.last_ended(at("2026-12-09T09:30:00Z")),
            ended(None, "2026-12-09T08:00:00Z")
        );
        assert_eq!(rule.last_ended(at("2026-12-09T07:59:59Z")), None, "it still holds");
        assert_eq!(
            rule.last_ended(at("2026-12-10T08:00:01Z")),
            None,
            "it ended more than 24 h ago"
        );
    }

    #[test]
    fn a_recurring_period_across_midnight_gives_the_window_that_ended_this_morning() {
        // Friday 22:00 until Saturday 07:00 in São Paulo (UTC-3).
        let rule = rule(night(FRIDAY), None, "America/Sao_Paulo");

        assert_eq!(
            rule.last_ended(at("2026-12-12T14:00:00Z")),
            ended(Some("2026-12-12T01:00:00Z"), "2026-12-12T10:00:00Z")
        );
        assert_eq!(
            rule.last_ended(at("2026-12-12T09:59:00Z")),
            None,
            "Saturday 06:59 still holds"
        );
        assert_eq!(
            rule.last_ended(at("2026-12-13T10:00:01Z")),
            None,
            "a day later the window is older than 24 h"
        );
    }

    #[test]
    fn a_window_on_an_unmarked_day_is_not_a_period() {
        // Thursday night is not marked: Friday morning has nothing to summarize.
        let rule = rule(night(FRIDAY), None, "UTC");

        assert_eq!(rule.last_ended(at("2026-12-11T09:00:00Z")), None);
    }

    #[test]
    fn a_same_day_window_that_ended_earlier_today_is_found() {
        let lunch = Some(Recurring {
            from: 12 * 60,
            to: 14 * 60,
            days: FRIDAY,
        });
        let rule = rule(lunch, None, "UTC");

        assert_eq!(
            rule.last_ended(at("2026-12-11T15:00:00Z")),
            ended(Some("2026-12-11T12:00:00Z"), "2026-12-11T14:00:00Z")
        );
    }

    #[test]
    fn the_manual_period_that_reaches_the_window_joins_it() {
        // The Friday night window ended 07:00 UTC Saturday; the manual period ran on to 09:00.
        let joined = rule(night(FRIDAY), Some("2026-12-12T09:00:00Z"), "UTC");

        assert_eq!(
            joined.last_ended(at("2026-12-12T12:00:00Z")),
            ended(Some("2026-12-11T22:00:00Z"), "2026-12-12T09:00:00Z")
        );

        // A manual period that ended before the window began leaves the later end, the window.
        let apart = rule(night(FRIDAY), Some("2026-12-11T10:00:00Z"), "UTC");

        assert_eq!(
            apart.last_ended(at("2026-12-12T12:00:00Z")),
            ended(Some("2026-12-11T22:00:00Z"), "2026-12-12T07:00:00Z")
        );
    }

    #[test]
    fn the_recurring_window_holds_now_so_the_manual_end_is_not_a_summary() {
        let rule = rule(night(FRIDAY), Some("2026-12-11T20:00:00Z"), "UTC");

        assert_eq!(rule.last_ended(at("2026-12-11T23:00:00Z")), None);
    }

    #[test]
    fn nothing_set_nothing_ended() {
        assert_eq!(rule(None, None, "UTC").last_ended(at("2026-12-09T12:00:00Z")), None);
    }

    #[test]
    fn the_window_across_the_spring_forward_ends_at_07_local() {
        let saturday_night = Some(Recurring {
            from: 22 * 60,
            to: 7 * 60,
            days: Weekdays(0b010_0000),
        });
        let rule = rule(saturday_night, None, NEW_YORK);

        assert_eq!(
            rule.last_ended(at("2026-03-08T15:00:00Z")),
            ended(Some("2026-03-08T03:00:00Z"), "2026-03-08T11:00:00Z")
        );
    }
}
