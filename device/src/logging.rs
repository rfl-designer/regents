use crate::config::Result;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};
use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::fmt::writer::MakeWriterExt;

const FILE_PREFIX: &str = "regents-device";
const POLL: Duration = Duration::from_millis(500);

pub fn init() -> Option<WorkerGuard> {
    let file = log_dir().and_then(|dir| {
        RollingFileAppender::builder()
            .rotation(Rotation::DAILY)
            .filename_prefix(FILE_PREFIX)
            .filename_suffix("log")
            .max_log_files(7)
            .build(dir)
            .ok()
    });
    match file {
        Some(file) => {
            let (writer, guard) = tracing_appender::non_blocking(file);
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(std::io::stderr.and(writer))
                .init();
            Some(guard)
        }
        None => {
            tracing_subscriber::fmt()
                .with_ansi(false)
                .with_writer(std::io::stderr)
                .init();
            tracing::warn!("não consegui abrir a pasta de logs; registro só no stderr");
            None
        }
    }
}

pub fn show(follow: bool) -> Result<()> {
    let dir = log_dir().ok_or("não achei a pasta de logs: defina HOME ou XDG_STATE_HOME")?;
    let mut day = newest_day(&dir).ok_or_else(|| format!("Nenhum log do daemon em {}.", dir.display()))?;
    let mut file = open_day(&dir, &day)?;
    if day != today() {
        eprintln!("O daemon não gravou log hoje; este é o de {day} (UTC).");
    }
    let stdout = io::stdout();
    let mut out = stdout.lock();
    loop {
        io::copy(&mut file, &mut out)?;
        out.flush()?;
        if !follow {
            return Ok(());
        }
        thread::sleep(POLL);
        let now = today();
        if now != day
            && let Ok(next) = open_day(&dir, &now)
        {
            day = now;
            file = next;
        }
    }
}

fn open_day(dir: &Path, day: &str) -> Result<File> {
    let path = dir.join(format!("{FILE_PREFIX}.{day}.log"));
    File::open(&path).map_err(|error| format!("Não consegui abrir {}: {error}", path.display()).into())
}

/// The day of the newest log file: the names sort by date.
fn newest_day(dir: &Path) -> Option<String> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|entry| {
            let name = entry.ok()?.file_name().into_string().ok()?;
            let day = name
                .strip_prefix(FILE_PREFIX)?
                .strip_prefix('.')?
                .strip_suffix(".log")?;
            Some(day.to_owned())
        })
        .max()
}

fn today() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    civil_day(i64::try_from(secs).unwrap_or(i64::MAX))
}

// Howard Hinnant's civil_from_days: the UTC date the appender names files with, without a date crate.
fn civil_day(unix_secs: i64) -> String {
    let z = unix_secs.div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}")
}

fn log_dir() -> Option<PathBuf> {
    let var = |name| {
        std::env::var_os(name)
            .filter(|value| !value.is_empty())
            .map(PathBuf::from)
    };
    let state = var("XDG_STATE_HOME").or_else(|| var("HOME").map(|home| home.join(".local/state")))?;
    Some(state.join("regents-device/logs"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn civil_day_matches_known_utc_dates() {
        assert_eq!(civil_day(-1), "1969-12-31");
        assert_eq!(civil_day(0), "1970-01-01");
        assert_eq!(civil_day(951_782_400), "2000-02-29");
        assert_eq!(civil_day(1_700_000_000), "2023-11-14");
    }
}
