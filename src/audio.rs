//! OS-level per-process audio mute control for DC Universe Online.
//!
//! Mutes all audio streams owned by the connected `DCGAME.EXE` process without
//! touching game memory or sending desktop keystrokes.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RESYNC_INTERVAL: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioState {
    pub muted: bool,
    pub stream_count: usize,
    pub error: Option<String>,
    pub busy: bool,
}

#[derive(Default)]
struct Shared {
    state: AudioState,
}

pub struct AudioController {
    shared: Arc<Mutex<Shared>>,
    desired_muted: Option<bool>,
    last_pid: Option<i32>,
    last_sync: Option<Instant>,
}

impl Default for AudioController {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioController {
    pub fn new() -> Self {
        Self {
            shared: Arc::new(Mutex::new(Shared::default())),
            desired_muted: None,
            last_pid: None,
            last_sync: None,
        }
    }

    pub fn state(&self) -> AudioState {
        self.shared
            .lock()
            .map(|s| s.state.clone())
            .unwrap_or_default()
    }

    /// Toggle mute for the connected game process on a background thread.
    pub fn toggle(&mut self, pid: i32) {
        let current = self.desired_muted.unwrap_or_else(|| self.state().muted);
        let next = !current;
        self.desired_muted = Some(next);
        self.last_pid = Some(pid);
        self.last_sync = Some(Instant::now());
        self.spawn_apply(pid, next);
    }

    /// Sync current audio state on first attach, or re-apply mute periodically
    /// while muted so newly spawned game audio streams (zone changes, cutscenes)
    /// are also muted.
    pub fn poll(&mut self, pid: Option<i32>) {
        let Some(pid) = pid else {
            if self.last_pid.is_some() {
                self.last_pid = None;
                self.desired_muted = None;
                self.last_sync = None;
                if let Ok(mut guard) = self.shared.lock() {
                    guard.state = AudioState::default();
                }
            }
            return;
        };

        let pid_changed = self.last_pid != Some(pid);
        if pid_changed {
            self.last_pid = Some(pid);
            self.last_sync = None;
        }

        let now = Instant::now();
        let due = self
            .last_sync
            .is_none_or(|prev| now.duration_since(prev) >= RESYNC_INTERVAL);
        if !due {
            return;
        }

        if let Some(desired) = self.desired_muted {
            // Only re-enforce periodically while muted (to catch new streams).
            if desired || pid_changed {
                self.last_sync = Some(now);
                self.spawn_apply(pid, desired);
            }
        } else {
            self.last_sync = Some(now);
            self.spawn_query(pid);
        }
    }

    fn spawn_apply(&self, pid: i32, muted: bool) {
        let Ok(mut guard) = self.shared.lock() else {
            return;
        };
        if guard.state.busy {
            return;
        }
        guard.state.busy = true;
        guard.state.muted = muted;
        guard.state.error = None;
        drop(guard);

        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let result = set_process_muted(pid, muted);
            if let Ok(mut guard) = shared.lock() {
                guard.state.busy = false;
                match result {
                    Ok(count) => {
                        guard.state.muted = muted;
                        guard.state.stream_count = count;
                        guard.state.error = None;
                    }
                    Err(err) => {
                        guard.state.error = Some(err);
                    }
                }
            }
        });
    }

    fn spawn_query(&self, pid: i32) {
        let Ok(mut guard) = self.shared.lock() else {
            return;
        };
        if guard.state.busy {
            return;
        }
        guard.state.busy = true;
        drop(guard);

        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let result = query_process_streams(pid);
            if let Ok(mut guard) = shared.lock() {
                guard.state.busy = false;
                match result {
                    Ok(streams) => {
                        guard.state.stream_count = streams.len();
                        guard.state.muted =
                            !streams.is_empty() && streams.iter().all(|(_, muted)| *muted);
                        guard.state.error = None;
                    }
                    Err(err) => {
                        guard.state.error = Some(err);
                    }
                }
            }
        });
    }
}

/// Parses `pactl list sink-inputs` output and returns `(sink_input_id, muted)`
/// for every stream owned by `pid`.
pub fn parse_pactl_sink_inputs(output: &str, pid: i32) -> Vec<(u32, bool)> {
    let mut results = Vec::new();
    let mut current_id: Option<u32> = None;
    let mut current_muted = false;
    let mut current_pid: Option<i32> = None;

    let flush = |id: Option<u32>,
                 muted: bool,
                 stream_pid: Option<i32>,
                 out: &mut Vec<(u32, bool)>| {
        if let (Some(id), Some(spid)) = (id, stream_pid)
            && spid == pid
        {
            out.push((id, muted));
        }
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Sink Input #") {
            flush(current_id, current_muted, current_pid, &mut results);
            current_id = rest.trim().parse::<u32>().ok();
            current_muted = false;
            current_pid = None;
        } else if let Some(val) = trimmed.strip_prefix("Mute:") {
            current_muted = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("application.process.id =") {
            let cleaned = val.trim().trim_matches('"');
            current_pid = cleaned.parse::<i32>().ok();
        }
    }
    flush(current_id, current_muted, current_pid, &mut results);
    results
}

#[cfg(target_os = "linux")]
fn query_process_streams(pid: i32) -> Result<Vec<(u32, bool)>, String> {
    let output = std::process::Command::new("pactl")
        .args(["list", "sink-inputs"])
        .output()
        .map_err(|e| format!("pactl unavailable: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("pactl failed: {}", stderr.trim()));
    }
    let stdout = String::from_utf8_lossy(&output.stdout);
    Ok(parse_pactl_sink_inputs(&stdout, pid))
}

#[cfg(target_os = "linux")]
fn set_process_muted(pid: i32, muted: bool) -> Result<usize, String> {
    let streams = query_process_streams(pid)?;
    let flag = if muted { "1" } else { "0" };
    for &(id, already_muted) in &streams {
        if already_muted == muted {
            continue;
        }
        let status = std::process::Command::new("pactl")
            .args(["set-sink-input-mute", &id.to_string(), flag])
            .status()
            .map_err(|e| format!("pactl mute failed: {e}"))?;
        if !status.success() {
            return Err(format!("pactl failed to update stream #{id}"));
        }
    }
    Ok(streams.len())
}

#[cfg(not(target_os = "linux"))]
fn query_process_streams(_pid: i32) -> Result<Vec<(u32, bool)>, String> {
    Err("Per-process audio mute is currently supported on Linux (PipeWire/PulseAudio).".into())
}

#[cfg(not(target_os = "linux"))]
fn set_process_muted(_pid: i32, _muted: bool) -> Result<usize, String> {
    Err("Per-process audio mute is currently supported on Linux (PipeWire/PulseAudio).".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_multiple_dcuo_sink_inputs_by_pid() {
        let sample = r#"Sink Input #64265
	Driver: PipeWire
	Mute: no
	Properties:
		application.name = "DC Universe Online"
		application.process.id = "3331484"
		application.process.binary = "wine64-preloader"

Sink Input #64299
	Driver: PipeWire
	Mute: yes
	Properties:
		application.name = "DC Universe Online"
		application.process.id = "3331484"

Sink Input #99999
	Driver: PipeWire
	Mute: no
	Properties:
		application.name = "Firefox"
		application.process.id = "12345"
"#;
        assert_eq!(
            parse_pactl_sink_inputs(sample, 3331484),
            vec![(64265, false), (64299, true)]
        );
        assert_eq!(parse_pactl_sink_inputs(sample, 12345), vec![(99999, false)]);
        assert!(parse_pactl_sink_inputs(sample, 555).is_empty());
    }
}
