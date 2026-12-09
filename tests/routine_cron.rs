use app::actions::routines::{CronError, next_after, schedule_words, upcoming, validate_cron};
use laravel::time::Timestamp;

const SAO_PAULO: &str = "America/Sao_Paulo";

fn at(iso: &str) -> Timestamp {
    iso.parse().expect("a valid timestamp")
}

#[laravel::test]
fn a_cron_every_five_minutes_is_refused_with_the_minimum_interval() {
    let error = validate_cron("*/5 * * * *", SAO_PAULO, at("2026-12-08T12:00:00Z")).unwrap_err();

    assert_eq!(error, CronError::TooFrequent);
    assert_eq!(
        error.to_string(),
        "O intervalo mínimo entre duas execuções é 15 minutos."
    );
}

#[laravel::test]
fn a_cron_that_keeps_fifteen_minutes_is_accepted() {
    for cron in ["*/15 * * * *", "0 9 * * 1-5", "0 * * * *", "0 9 * * *"] {
        validate_cron(cron, SAO_PAULO, at("2026-12-08T12:00:00Z")).expect(cron);
    }
}

#[laravel::test]
fn a_gap_of_fourteen_minutes_inside_the_next_48_hours_is_refused() {
    // 09:00 and 09:14 are 14 minutes apart, and the 2nd one only matters because the check reads every pair.
    let error = validate_cron("0,14 9 * * *", SAO_PAULO, at("2026-12-08T12:00:00Z")).unwrap_err();

    assert_eq!(error, CronError::TooFrequent);
}

#[laravel::test]
fn a_cron_that_starts_after_48_hours_is_checked_from_its_first_hour() {
    for cron in ["*/5 * 20 * *", "0,5 9 25 * *"] {
        let error = validate_cron(cron, SAO_PAULO, at("2026-12-09T12:00:00Z")).unwrap_err();

        assert_eq!(error, CronError::TooFrequent, "{cron}");
    }
}

#[laravel::test]
fn every_45_minutes_is_not_put_in_words_because_the_hour_turns_15_minutes_after() {
    assert_eq!(schedule_words("*/45 * * * *"), "*/45 * * * *");
    assert_eq!(schedule_words("*/30 * * * *"), "A cada 30 min");
}

#[laravel::test]
fn a_cron_without_five_fields_or_with_a_bad_field_is_refused() {
    for cron in [
        "",
        "* * * *",
        "0 0 9 * * *",
        "0 9 * * * *",
        "61 * * * *",
        "@daily",
        "a b c d e",
    ] {
        assert_eq!(
            validate_cron(cron, SAO_PAULO, at("2026-12-08T12:00:00Z")),
            Err(CronError::Syntax),
            "{cron:?}"
        );
    }
    assert_eq!(
        CronError::Syntax.to_string(),
        "A agenda precisa de 5 campos de cron válidos (minuto hora dia mês dia-da-semana)."
    );
}

#[laravel::test]
fn a_schedule_that_never_fires_says_so() {
    let from = at("2026-12-08T12:00:00Z");
    assert_eq!(validate_cron("0 9 31 2 *", SAO_PAULO, from), Err(CronError::Never));
    assert_eq!(CronError::Never.to_string(), "Esta agenda nunca dispara.");
}

#[laravel::test]
fn the_next_hours_follow_the_timezone_of_the_workspace() {
    // 12:00 UTC is 09:00 in São Paulo (UTC-3 in December), so the next 09:00 there is tomorrow.
    let from = at("2026-12-08T12:00:00Z");

    let next = upcoming("0 9 * * *", SAO_PAULO, from, 3).unwrap();
    assert_eq!(
        next,
        [
            at("2026-12-09T12:00:00Z"),
            at("2026-12-10T12:00:00Z"),
            at("2026-12-11T12:00:00Z")
        ]
    );
    assert_eq!(
        next_after("0 9 * * *", "Asia/Tokyo", from).unwrap(),
        at("2026-12-09T00:00:00Z")
    );
}

#[laravel::test]
fn the_hour_turns_the_local_day_not_the_utc_day() {
    // 23:30 of Dec 7 in São Paulo is 02:30 UTC of Dec 8: local midnight comes 30 minutes later.
    let next = next_after("0 0 * * *", SAO_PAULO, at("2026-12-08T02:30:00Z")).unwrap();

    assert_eq!(next, at("2026-12-08T03:00:00Z"));
}

#[laravel::test]
fn the_next_hour_is_always_after_now_even_when_now_is_an_exact_hour() {
    let now = at("2026-12-08T12:00:00Z");

    assert_eq!(
        next_after("0 9 * * *", SAO_PAULO, now).unwrap(),
        at("2026-12-09T12:00:00Z")
    );
}
