//! A plain text log on this PC. It is never sent anywhere.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use windows::Win32::System::SystemInformation::GetLocalTime;

struct Log {
    folder: PathBuf,
    role: &'static str,
}

static LOG: OnceLock<Log> = OnceLock::new();
const MAX_BYTES: u64 = 1_000_000;

/// `role` says which of our processes writes the line.
pub fn start(folder: &Path, role: &'static str) {
    let _ = fs::create_dir_all(folder);
    let file = folder.join("log.txt");
    if fs::metadata(&file).is_ok_and(|m| m.len() > MAX_BYTES) {
        let _ = fs::rename(&file, folder.join("log-old.txt"));
    }
    let _ = LOG.set(Log { folder: folder.to_owned(), role });
}

pub fn folder() -> Option<&'static Path> {
    LOG.get().map(|l| l.folder.as_path())
}

/// Local time, for example `2026-12-26 17:03:12.045`.
pub fn timestamp() -> String {
    // SAFETY: takes nothing and returns a plain struct.
    let t = unsafe { GetLocalTime() };
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

/// Adds one line. A log that can't be written must never stop the app.
pub fn write(message: &str) {
    let Some(log) = LOG.get() else { return };
    let line = format!("{} {}[{}] {message}\r\n", timestamp(), log.role, std::process::id());
    // One write call per line, so lines from two processes don't mix.
    if let Ok(mut file) =
        OpenOptions::new().create(true).append(true).open(log.folder.join("log.txt"))
    {
        let _ = file.write_all(line.as_bytes());
    }
}
