use crate::support;

use app::models::{User, forever};
use laravel::model::update;
use laravel::testing::prelude::*;
use laravel::time::ToSpan;
use serde_json::json;
use support::world::{World, world};

async fn fresh(user: &User) -> laravel::Result<User> {
    User::find_or_fail(user.id).await
}

#[laravel::test]
async fn a_manual_period_ends_after_the_minutes_asked_and_only_for_the_acting_user(
    app: Application,
) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;
    let before = laravel::now().timestamp();

    app.put("/do-not-disturb")
        .acting_as(&ana)
        .json(json!({ "minutes": 90 }))
        .await
        .assert_redirect();

    let until = fresh(&ana).await?.dnd_until.expect("a manual period");
    assert!(until >= before + 90.minutes() && until <= laravel::now().timestamp() + 90.minutes());
    assert_eq!(fresh(&bia).await?.dnd_until, None, "another user is untouched");

    Ok(())
}

#[laravel::test]
async fn a_manual_period_over_7_days_or_without_a_length_is_refused(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    for body in [
        json!({ "minutes": 7 * 24 * 60 + 1 }),
        json!({ "minutes": 0 }),
        json!({ "minutes": -5 }),
        json!({}),
        json!({ "minutes": 30, "until": "tomorrow" }),
        json!({ "until": "next-week" }),
    ] {
        app.put("/do-not-disturb")
            .acting_as(&ana)
            .json(body.clone())
            .await
            .assert_status(422);
        assert_eq!(fresh(&ana).await?.dnd_until, None, "{body}");
    }

    Ok(())
}

#[laravel::test]
async fn exactly_7_days_is_the_longest_manual_period(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    app.put("/do-not-disturb")
        .acting_as(&ana)
        .json(json!({ "minutes": 7 * 24 * 60 }))
        .await
        .assert_redirect();

    assert!(fresh(&ana).await?.dnd_until.is_some());

    Ok(())
}

#[laravel::test]
async fn until_tomorrow_is_08_in_the_zone_of_the_user_and_forever_is_the_far_instant(
    app: Application,
) -> laravel::Result<()> {
    let mut ana = User::factory().create().await?;
    update!(ana {
        timezone: "Asia/Tokyo".to_owned()
    })
    .await?;
    app.travel_to("2026-12-11T23:30:00Z".parse::<laravel::time::Timestamp>().unwrap());

    app.put("/do-not-disturb")
        .acting_as(&ana)
        .json(json!({ "until": "tomorrow" }))
        .await
        .assert_redirect();

    // It is Saturday 08:30 in Tokyo: "tomorrow 08:00" is Sunday 08:00 there.
    let until = fresh(&ana).await?.dnd_until.expect("a manual period");
    assert_eq!(
        until,
        "2026-12-12T23:00:00Z".parse::<laravel::time::Timestamp>().unwrap()
    );

    app.put("/do-not-disturb")
        .acting_as(&ana)
        .json(json!({ "until": "forever" }))
        .await
        .assert_redirect();

    assert_eq!(fresh(&ana).await?.dnd_until, Some(forever()));

    // At 07:50 in Tokyo "tomorrow 08:00" is still the next day, not 10 minutes away.
    app.travel_to("2026-12-11T22:50:00Z".parse::<laravel::time::Timestamp>().unwrap());
    app.put("/do-not-disturb")
        .acting_as(&ana)
        .json(json!({ "until": "tomorrow" }))
        .await
        .assert_redirect();
    assert_eq!(
        fresh(&ana).await?.dnd_until,
        Some("2026-12-12T23:00:00Z".parse::<laravel::time::Timestamp>().unwrap())
    );

    Ok(())
}

#[laravel::test]
async fn turning_the_manual_period_off_keeps_the_recurring_one(app: Application) -> laravel::Result<()> {
    let mut ana = User::factory().create().await?;
    update!(ana {
        dnd_until: laravel::now().timestamp() + 1.hour(),
        dnd_from: 22 * 60,
        dnd_to: 7 * 60,
        dnd_days: 0b001_1111,
    })
    .await?;

    app.delete("/do-not-disturb").acting_as(&ana).await.assert_redirect();

    let ana = fresh(&ana).await?;
    assert_eq!(ana.dnd_until, None);
    assert_eq!(ana.dnd_from, Some(22 * 60));

    Ok(())
}

#[laravel::test]
async fn the_recurring_period_is_saved_in_minutes_and_marked_days(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    app.put("/do-not-disturb/schedule")
        .acting_as(&ana)
        .json(json!({ "from": "22:30", "to": "07:00", "days": [1, 2, 3, 4, 5] }))
        .await
        .assert_redirect();

    let ana = fresh(&ana).await?;
    assert_eq!(
        (ana.dnd_from, ana.dnd_to, ana.dnd_days),
        (Some(22 * 60 + 30), Some(7 * 60), 0b001_1111)
    );

    app.delete("/do-not-disturb/schedule")
        .acting_as(&ana)
        .await
        .assert_redirect();

    let ana = fresh(&ana).await?;
    assert_eq!((ana.dnd_from, ana.dnd_to, ana.dnd_days), (None, None, 0));

    Ok(())
}

#[laravel::test]
async fn an_unknown_end_of_the_manual_period_is_refused_in_portuguese(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    app.put("/do-not-disturb")
        .acting_as(&ana)
        .json(json!({ "until": "next_week" }))
        .await
        .assert_invalid_messages(&[("until", "Escolha até amanhã ou até desligar.")]);

    Ok(())
}

#[laravel::test]
async fn a_recurring_period_with_no_length_hour_or_day_is_refused(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;

    for body in [
        json!({ "from": "22:00", "to": "22:00", "days": [1] }),
        json!({ "from": "25:00", "to": "07:00", "days": [1] }),
        json!({ "from": "22:00", "to": "7h", "days": [1] }),
        json!({ "from": "+7:00", "to": "22:00", "days": [1] }),
        json!({ "from": "22:00", "to": "-7:00", "days": [1] }),
        json!({ "from": "22:00", "to": " 7:00", "days": [1] }),
        json!({ "from": "22:00", "to": "07:00", "days": [] }),
        json!({ "from": "22:00", "to": "07:00", "days": [8] }),
        json!({ "from": "22:00", "to": "07:00", "days": [0] }),
    ] {
        app.put("/do-not-disturb/schedule")
            .acting_as(&ana)
            .json(body.clone())
            .await
            .assert_status(422);
        assert_eq!(fresh(&ana).await?.dnd_from, None, "{body}");
    }

    Ok(())
}

#[laravel::test]
async fn the_user_picks_a_zone_and_the_preview_and_an_unknown_zone_is_refused(app: Application) -> laravel::Result<()> {
    let ana = User::factory().create().await?;
    let bia = User::factory().create().await?;

    app.put("/notification-settings")
        .acting_as(&ana)
        .json(json!({ "timezone": "America/New_York", "hide_preview": true }))
        .await
        .assert_redirect();

    let saved = fresh(&ana).await?;
    assert_eq!(saved.timezone.as_deref(), Some("America/New_York"));
    assert!(saved.hide_preview);
    assert_eq!(fresh(&bia).await?.timezone, None);

    for zone in ["Mars/Olympus", "Etc/Unknown", ""] {
        app.put("/notification-settings")
            .acting_as(&ana)
            .json(json!({ "timezone": zone, "hide_preview": false }))
            .await
            .assert_status(422);
    }
    let kept = fresh(&ana).await?;
    assert_eq!(kept.timezone.as_deref(), Some("America/New_York"));
    assert!(kept.hide_preview, "a refused form changes nothing");

    Ok(())
}

#[laravel::test]
async fn a_guest_changes_nothing(app: Application) -> laravel::Result<()> {
    app.put("/do-not-disturb")
        .json(json!({ "minutes": 30 }))
        .await
        .assert_status(401);
    app.put("/notification-settings")
        .json(json!({ "timezone": "UTC", "hide_preview": true }))
        .await
        .assert_status(401);

    Ok(())
}

fn page_url(world: &World) -> String {
    format!("/workspaces/{}/notifications", world.workspace.id)
}

#[laravel::test]
async fn the_page_shows_own_settings_zone_browsers_and_the_moon_of_the_shell(app: Application) -> laravel::Result<()> {
    let world = world().await?;
    let mut owner = world.owner.clone();
    update!(owner {
        dnd_until: laravel::now().timestamp() + 1.hour(),
        hide_preview: true,
    })
    .await?;

    app.get(page_url(&world))
        .acting_as(&owner)
        .await
        .assert_inertia()
        .component("notifications/Show")
        .equals("settings.hide_preview", true)
        .equals("settings.timezone", world.workspace.timezone.as_str())
        .equals("settings.manual.forever", false)
        .has("settings.manual.until")
        .equals("settings.schedule", serde_json::Value::Null)
        .equals("shell.do_not_disturb", true)
        .equals("shell.do_not_disturb_manual", true)
        .has_count("subscriptions", 0);

    Ok(())
}

#[laravel::test]
async fn the_shell_shows_no_moon_outside_the_period(app: Application) -> laravel::Result<()> {
    let world = world().await?;

    app.get(page_url(&world))
        .acting_as(&world.owner)
        .await
        .assert_inertia()
        .equals("shell.do_not_disturb", false)
        .equals("shell.do_not_disturb_manual", false)
        .equals("settings.manual", serde_json::Value::Null)
        .equals("settings.schedule_until", serde_json::Value::Null);

    Ok(())
}
