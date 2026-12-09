use laravel::model::update;
use laravel::time::{Timestamp, ToSpan};

use crate::models::{User, forever};

/// The longest manual period, except "until I turn it off".
pub const MAX_MINUTES: i64 = 7 * 24 * 60;

pub enum Period {
    Minutes(i64),
    Tomorrow,
    Forever,
}

/// The manual period starts now; the recurring one is not touched.
pub async fn start(user: &User, period: Period) -> laravel::Result<()> {
    let now = laravel::now().timestamp();
    let until = match period {
        Period::Minutes(minutes) => now + minutes.minutes(),
        Period::Tomorrow => tomorrow_morning(now, &user.effective_timezone().await?)?,
        Period::Forever => forever(),
    };
    let mut user = user.clone();
    update!(user { dnd_until: until }).await?;

    Ok(())
}

pub async fn stop(user: &User) -> laravel::Result<()> {
    let mut user = user.clone();
    update!(user {
        dnd_until: None::<Timestamp>
    })
    .await?;

    Ok(())
}

/// `from` and `to` are minutes after local midnight; `days` marks Monday as bit 0.
pub async fn set_schedule(user: &User, from: i32, to: i32, days: i32) -> laravel::Result<()> {
    let mut user = user.clone();
    update!(user {
        dnd_from: from,
        dnd_to: to,
        dnd_days: days,
    })
    .await?;

    Ok(())
}

pub async fn clear_schedule(user: &User) -> laravel::Result<()> {
    let mut user = user.clone();
    update!(user {
        dnd_from: None::<i32>,
        dnd_to: None::<i32>,
        dnd_days: 0,
    })
    .await?;

    Ok(())
}

pub async fn save_settings(user: &User, timezone: &str, hide_preview: bool) -> laravel::Result<()> {
    let mut user = user.clone();
    update!(user {
        timezone: timezone.to_owned(),
        hide_preview: hide_preview,
    })
    .await?;

    Ok(())
}

/// The next 08:00 in the zone of the `User`: before 08:00 that is this morning, so a period set at 01:00 ends at 08:00.
pub fn tomorrow_morning(now: Timestamp, timezone: &str) -> laravel::Result<Timestamp> {
    let local = now.in_tz(timezone)?;
    let day = if local.hour() < 8 {
        local.date()
    } else {
        local.date().tomorrow()?
    };

    Ok(day.at(8, 0, 0, 0).in_tz(timezone)?.timestamp())
}
