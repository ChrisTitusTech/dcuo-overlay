//! Bounded in-memory and on-disk combat event trace for diagnosing live runs.
use std::{
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_MEMORY_ENTRIES: usize = 120;
const MAX_FILE_BYTES: u64 = 512 * 1024;

#[derive(Default)]
struct LogState {
    entries: VecDeque<String>,
    last_message: String,
    repeat_count: u32,
}

static LOG: OnceLock<Mutex<LogState>> = OnceLock::new();

fn state() -> &'static Mutex<LogState> {
    LOG.get_or_init(|| Mutex::new(LogState::default()))
}

pub fn log_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("LOCALAPPDATA").map(PathBuf::from)?;
    #[cfg(not(target_os = "windows"))]
    let base = std::env::var_os("XDG_DATA_HOME")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))?;
    Some(base.join("dcuo-companion").join("combat.log"))
}

fn timestamp_utc() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let secs_of_day = total_secs % 86_400;
    let h = secs_of_day / 3600;
    let m = (secs_of_day % 3600) / 60;
    let s = secs_of_day % 60;
    format!("{h:02}:{m:02}:{s:02}.{millis:03}Z")
}

fn append_disk(line: &str) {
    if cfg!(test) {
        return;
    }
    let Some(path) = log_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(&path)
        && meta.len() >= MAX_FILE_BYTES
    {
        let rotated = path.with_extension("log.prev");
        let _ = fs::rename(&path, rotated);
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(&path) {
        let _ = writeln!(file, "{line}");
    }
}

pub fn record(category: &str, message: impl AsRef<str>) {
    let msg = message.as_ref().replace(['\n', '\r'], " ");
    let key = format!("[{category}] {msg}");
    let line = format!("{} {key}", timestamp_utc());
    if let Ok(mut guard) = state().lock() {
        if guard.last_message == key {
            guard.repeat_count = guard.repeat_count.saturating_add(1);
            let count = guard.repeat_count + 1;
            if let Some(back) = guard.entries.back_mut() {
                *back = format!("{line} (x{count})");
            }
            return;
        }
        guard.last_message = key;
        guard.repeat_count = 0;
        if guard.entries.len() == MAX_MEMORY_ENTRIES {
            guard.entries.pop_front();
        }
        guard.entries.push_back(line.clone());
    }
    append_disk(&line);
}

pub fn recent() -> Vec<String> {
    state()
        .lock()
        .map(|guard| guard.entries.iter().cloned().collect())
        .unwrap_or_default()
}

pub fn clear() {
    if let Ok(mut guard) = state().lock() {
        guard.entries.clear();
        guard.last_message.clear();
        guard.repeat_count = 0;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deduplicates_consecutive_identical_events_and_bounds_ring() {
        clear();
        record("test", "alpha");
        record("test", "alpha");
        record("test", "beta");
        let rows = recent();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].contains("[test] alpha (x2)"));
        assert!(rows[1].contains("[test] beta"));
        clear();
    }
}
