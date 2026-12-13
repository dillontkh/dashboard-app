//! Minimal append-only file logging (std-only, no logging crate).
//!
//! The app runs with `windows_subsystem = "windows"` in release, so `eprintln!`
//! diagnostics vanish. `log_line` appends timestamped lines to
//! `<config_dir>/xeneon-dashboard/logs/app.log`, rotating to `app.log.old`
//! past 1 MB. All failures are ignored: logging must never crash the app.

use std::fs::OpenOptions;
use std::io::Write;
use std::path::PathBuf;
use std::sync::Mutex;

/// `log_line` is called from the UI thread and from stream threads;
/// serialize the rotate+append sequence so concurrent callers cannot
/// interleave a rename with another caller's append.
static LOG_LOCK: Mutex<()> = Mutex::new(());

const MAX_LOG_BYTES: u64 = 1_000_000;

pub fn log_path() -> PathBuf {
    crate::config::config_base_dir()
        .join("logs")
        .join("app.log")
}

/// Append one timestamped line. Best-effort: every error is swallowed.
pub fn log_line(message: &str) {
    // Best-effort even if a previous holder panicked: recover the guard.
    let _guard = match LOG_LOCK.lock() {
        Ok(guard) => guard,
        Err(poisoned) => poisoned.into_inner(),
    };
    let path = log_path();
    if let Some(parent) = path.parent() {
        if std::fs::create_dir_all(parent).is_err() {
            return;
        }
    }
    if let Ok(meta) = std::fs::metadata(&path) {
        if meta.len() > MAX_LOG_BYTES {
            let old = path.with_extension("log.old");
            let _ = std::fs::remove_file(&old);
            let _ = std::fs::rename(&path, &old);
        }
    }
    let stamp = chrono::Local::now().format("%Y-%m-%d %H:%M:%S");
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "[{stamp}] {message}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_path_lives_under_logs_dir() {
        let path = log_path();
        assert!(
            path.ends_with("logs/app.log"),
            "unexpected log path: {path:?}"
        );
    }
}
