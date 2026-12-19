//! Bounded in-memory and on-disk combat event trace for diagnosing live runs.
use std::{
    borrow::Cow,
    collections::VecDeque,
    fs::{self, OpenOptions},
    io::Write,
    path::PathBuf,
    sync::{Mutex, OnceLock},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const MAX_MEMORY_ENTRIES: usize = 120;
const MAX_FILE_BYTES: u64 = 512 * 1024;
const MOVEMENT_ACK: &str = "[ack] movement acknowledged by native helper";
const MOVEMENT_SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const CAMP_RETURN_PREFIX: &str = "[state] Executing: Returning to camp (";
const PATROL_PREFIX: &str = "[state] Executing: Patrolling to ";

#[derive(Default)]
struct LogState {
    entries: VecDeque<String>,
    last_message: String,
    repeat_count: u32,
    movement_sample: Option<(Instant, u64)>,
    camp_return_sample: Option<Instant>,
}

impl LogState {
    // Successful Camp steps can arrive every 16 ms, interleaved with state
    // updates. Keep the full in-memory trace while sampling only those high-rate
    // progress lines on disk. Counts are cumulative, so intervening events never
    // require delayed writes with older timestamps.
    fn disk_line<'a>(&mut self, key: &str, line: &'a str, now: Instant) -> Option<Cow<'a, str>> {
        if key.starts_with(CAMP_RETURN_PREFIX) || key.starts_with(PATROL_PREFIX) {
            if let Some(last) = self.camp_return_sample
                && now.saturating_duration_since(last) < MOVEMENT_SAMPLE_INTERVAL
            {
                return None;
            }
            self.camp_return_sample = Some(now);
            return Some(Cow::Borrowed(line));
        }
        if key != MOVEMENT_ACK {
            return Some(Cow::Borrowed(line));
        }
        let Some((last, count)) = self.movement_sample.as_mut() else {
            self.movement_sample = Some((now, 1));
            return Some(Cow::Owned(format!(
                "{line} (movement acknowledgements total=1)"
            )));
        };
        *count = count.saturating_add(1);
        if now.saturating_duration_since(*last) < MOVEMENT_SAMPLE_INTERVAL {
            return None;
        }
        *last = now;
        Some(Cow::Owned(format!(
            "{line} (movement acknowledgements total={count})"
        )))
    }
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
    record_into(state(), category, message.as_ref());
}

fn record_into(log: &Mutex<LogState>, category: &str, message: &str) {
    let msg = message.replace(['\n', '\r'], " ");
    let key = format!("[{category}] {msg}");
    let line = format!("{} {key}", timestamp_utc());
    let mut disk_line = Some(Cow::Borrowed(line.as_str()));
    if let Ok(mut guard) = log.lock() {
        disk_line = guard.disk_line(&key, &line, Instant::now());
        if guard.last_message == key {
            guard.repeat_count = guard.repeat_count.saturating_add(1);
            let count = guard.repeat_count + 1;
            if let Some(back) = guard.entries.back_mut() {
                *back = format!("{line} (x{count})");
            }
            // Movement samples must still reach disk during an uninterrupted
            // run of identical acknowledgements.
            if key != MOVEMENT_ACK {
                return;
            }
        } else {
            guard.last_message = key;
            guard.repeat_count = 0;
            if guard.entries.len() == MAX_MEMORY_ENTRIES {
                guard.entries.pop_front();
            }
            guard.entries.push_back(line.clone());
        }
    }
    if let Some(line) = disk_line {
        append_disk(&line);
    }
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
        guard.movement_sample = None;
        guard.camp_return_sample = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_only_successful_movement_with_cumulative_counts() {
        let mut log = LogState::default();
        let start = Instant::now();
        let first = "12:00:00.000Z [ack] movement acknowledged by native helper";
        assert!(
            log.disk_line(MOVEMENT_ACK, first, start)
                .unwrap()
                .ends_with("total=1)")
        );
        for n in 1..60 {
            assert!(
                log.disk_line(MOVEMENT_ACK, first, start + Duration::from_millis(n * 16))
                    .is_none()
            );
            let progress = "12:00:00.016Z [state] Executing: Returning to camp (120u)";
            assert_eq!(
                log.disk_line("[state] progress", progress, start),
                Some(progress.into())
            );
            let camp_key = "[state] Executing: Returning to camp (120u)";
            let camp_line = "12:00:00.016Z [state] Executing: Returning to camp (120u)";
            let expected = (n == 1).then_some(Cow::Borrowed(camp_line));
            assert_eq!(
                log.disk_line(camp_key, camp_line, start + Duration::from_millis(n * 16)),
                expected
            );
        }
        let camp_later = "12:00:01.016Z [state] Executing: Returning to camp (80u)";
        assert_eq!(
            log.disk_line(
                "[state] Executing: Returning to camp (80u)",
                camp_later,
                start + Duration::from_millis(1016)
            ),
            Some(camp_later.into())
        );
        let patrol_key = "[state] Executing: Patrolling to B (150u)";
        let patrol_line = "12:00:01.032Z [state] Executing: Patrolling to B (150u)";
        assert_eq!(
            log.disk_line(patrol_key, patrol_line, start + Duration::from_millis(1032)),
            None
        );
        let patrol_later = "12:00:02.016Z [state] Executing: Patrolling to B (90u)";
        assert_eq!(
            log.disk_line(
                "[state] Executing: Patrolling to B (90u)",
                patrol_later,
                start + Duration::from_millis(2016)
            ),
            Some(patrol_later.into())
        );
        let latest = "12:00:01.000Z [ack] movement acknowledged by native helper";
        assert_eq!(
            log.disk_line(MOVEMENT_ACK, latest, start + Duration::from_secs(1)),
            Some(Cow::Owned(format!(
                "{latest} (movement acknowledgements total=61)"
            )))
        );
        for key in [
            "[guard] movement skipped: stale",
            "[ack] cast acknowledged by native helper",
            "[disconnect] failure",
            "[camp] arrived",
        ] {
            assert_eq!(log.disk_line(key, key, start), Some(key.into()));
        }
    }

    #[test]
    fn deduplicates_consecutive_identical_events_and_bounds_ring() {
        let log = Mutex::new(LogState::default());
        record_into(&log, "test", "alpha");
        record_into(&log, "test", "alpha");
        record_into(&log, "test", "beta");
        let rows = log.lock().unwrap().entries.clone();
        assert_eq!(rows.len(), 2);
        assert!(rows[0].contains("[test] alpha (x2)"));
        assert!(rows[1].contains("[test] beta"));
        for index in 0..MAX_MEMORY_ENTRIES {
            record_into(&log, "test", &index.to_string());
        }
        let guard = log.lock().unwrap();
        assert_eq!(guard.entries.len(), MAX_MEMORY_ENTRIES);
        assert!(guard.entries[0].ends_with("[test] 0"));
    }
}
