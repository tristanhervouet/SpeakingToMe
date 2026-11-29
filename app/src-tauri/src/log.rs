//! Small diagnostic log (`app.log` in the data folder), restarted at each
//! launch. It records events and timings only: never dictated text, never
//! keys other than the trigger.

use std::io::Write;
use std::path::PathBuf;
use std::sync::{Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

static FILE: OnceLock<Mutex<std::fs::File>> = OnceLock::new();

pub fn init(dir: &std::path::Path) {
    let path: PathBuf = dir.join("app.log");
    if let Ok(f) = std::fs::File::create(path) {
        let _ = FILE.set(Mutex::new(f));
    }
}

pub fn write(line: impl AsRef<str>) {
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let secs = (ms / 1000) % 86_400;
    let stamp = format!("{:02}:{:02}:{:02}.{:03} UTC", secs / 3600, secs / 60 % 60, secs % 60, ms % 1000);
    let line = format!("{stamp} {}", line.as_ref());
    eprintln!("{line}");
    if let Some(f) = FILE.get() {
        if let Ok(mut f) = f.lock() {
            let _ = writeln!(f, "{line}");
        }
    }
}

#[macro_export]
macro_rules! log {
    ($($arg:tt)*) => { $crate::log::write(format!($($arg)*)) };
}
