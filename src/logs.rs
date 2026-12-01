//! A small log file for bug reports, kept on this computer only:
//! `<data dir>/Editify/logs/editify.log`. It records the app version and OS
//! at start, messages shown to the user, and crashes (with a backtrace).
//! At 2 MB it moves to `editify.old.log`, so at most ~4 MB are kept.
//! Nothing is sent anywhere; the user can attach the file to a bug report.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_BYTES: u64 = 2 << 20;
static LOCK: Mutex<()> = Mutex::new(());

pub fn dir() -> PathBuf {
    dirs::data_dir()
        .unwrap_or_else(std::env::temp_dir)
        .join("Editify")
        .join("logs")
}

pub fn path() -> PathBuf {
    dir().join("editify.log")
}

pub fn info(msg: &str) {
    write_to(&path(), "INFO", msg);
}

pub fn error(msg: &str) {
    write_to(&path(), "ERROR", msg);
}

/// Logs the start and records panics (with a backtrace) before the default
/// handler runs.
pub fn init() {
    info(&format!(
        "Editify {} starting ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    ));
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let trace = std::backtrace::Backtrace::force_capture();
        write_to(&path(), "PANIC", &format!("{panic}\n{trace}"));
        default(panic);
    }));
}

fn write_to(file: &Path, level: &str, msg: &str) {
    // A failing log must never take the app down: errors are ignored.
    let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(parent) = file.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if std::fs::metadata(file).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = std::fs::rename(file, file.with_extension("old.log"));
    }
    let Ok(mut f) = OpenOptions::new().create(true).append(true).open(file) else {
        return;
    };
    // Later lines of a multi-line message are indented under the first.
    let body = msg.trim_end().replace('\n', "\n    ");
    let _ = writeln!(f, "{} {level} {body}", timestamp(SystemTime::now()));
}

/// `YYYY-MM-DD HH:MM:SS` in UTC.
fn timestamp(t: SystemTime) -> String {
    let secs = t.duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs()) as i64;
    let (days, rem) = (secs.div_euclid(86_400), secs.rem_euclid(86_400));
    // Days since 1970-01-01 to a civil date (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02}",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn formats_utc_timestamps() {
        let at = |s: u64| timestamp(UNIX_EPOCH + Duration::from_secs(s));
        assert_eq!(at(0), "1970-01-01 00:00:00");
        assert_eq!(at(951_782_400), "2000-02-29 00:00:00");
        assert_eq!(at(1_796_169_599), "2026-12-01 23:59:59");
    }

    #[test]
    fn appends_and_rotates() {
        let dir = std::env::temp_dir().join(format!("editify-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let file = dir.join("editify.log");
        write_to(&file, "INFO", "first");
        write_to(&file, "ERROR", "two\nlines");
        let text = std::fs::read_to_string(&file).unwrap();
        assert!(text.contains(" INFO first\n"), "{text}");
        assert!(text.contains(" ERROR two\n    lines\n"), "{text}");
        // Past the limit, the file moves aside and a new one starts.
        std::fs::write(&file, vec![b'x'; MAX_BYTES as usize + 1]).unwrap();
        write_to(&file, "INFO", "after");
        assert!(dir.join("editify.old.log").exists());
        assert!(std::fs::read_to_string(&file).unwrap().contains("after"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
