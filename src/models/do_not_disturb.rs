use laravel::time::Timestamp;

/// Seconds from the epoch to 9999-01-01: a manual period that ends only when the `User` turns it off.
const FOREVER: i64 = 253_370_764_800;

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
}
