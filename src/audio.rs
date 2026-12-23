//! OS-level per-process audio mute control for DC Universe Online.
//!
//! Mutes all audio streams owned by the connected `DCGAME.EXE` process without
//! touching game memory or sending desktop keystrokes.

use std::collections::HashMap;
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
    generation: u64,
    applied_generation: u64,
    applied_ok: bool,
}

pub struct AudioController {
    shared: Arc<Mutex<Shared>>,
    desired_muted: Option<bool>,
    desired_generation: u64,
    pending_apply: bool,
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
            desired_generation: 0,
            pending_apply: false,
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
        self.desired_generation = self.desired_generation.wrapping_add(1);
        self.pending_apply = true;
        self.last_pid = Some(pid);
        self.last_sync = Some(Instant::now());
        if let Ok(mut guard) = self.shared.lock() {
            guard.generation = self.desired_generation;
            guard.state.muted = next;
            guard.state.error = None;
        }
        if self.spawn_apply(pid, next, self.desired_generation) {
            self.pending_apply = false;
        }
    }

    /// Sync current audio state on first attach, or re-apply mute periodically
    /// while muted so newly spawned game audio streams (zone changes, cutscenes)
    /// are also muted.
    pub fn poll(&mut self, pid: Option<i32>) {
        let Some(pid) = pid else {
            if self.last_pid.is_some() {
                self.last_pid = None;
                self.desired_muted = None;
                self.desired_generation = self.desired_generation.wrapping_add(1);
                self.pending_apply = false;
                self.last_sync = None;
                if let Ok(mut guard) = self.shared.lock() {
                    guard.generation = self.desired_generation;
                    guard.applied_generation = 0;
                    guard.applied_ok = false;
                    guard.state = AudioState::default();
                }
            }
            return;
        };

        let pid_changed = self.last_pid != Some(pid);
        if pid_changed {
            self.last_pid = Some(pid);
            self.last_sync = None;
            if self.desired_muted.is_some() {
                self.pending_apply = true;
            }
        }

        if !self.pending_apply
            && self.desired_muted == Some(false)
            && let Ok(guard) = self.shared.lock()
            && !guard.state.busy
            && guard.applied_generation == self.desired_generation
            && guard.applied_ok
        {
            self.desired_muted = None;
        }

        let now = Instant::now();
        if self.pending_apply
            && let Some(desired) = self.desired_muted
        {
            if self.spawn_apply(pid, desired, self.desired_generation) {
                self.pending_apply = false;
                self.last_sync = Some(now);
            }
            return;
        }

        let due = self
            .last_sync
            .is_none_or(|prev| now.duration_since(prev) >= RESYNC_INTERVAL);
        if !due {
            return;
        }

        if let Some(desired) = self.desired_muted {
            if self.spawn_apply(pid, desired, self.desired_generation) {
                self.last_sync = Some(now);
            }
        } else if self.spawn_query(pid, self.desired_generation) {
            self.last_sync = Some(now);
        }
    }

    fn spawn_apply(&self, pid: i32, muted: bool, generation: u64) -> bool {
        let Ok(mut guard) = self.shared.lock() else {
            return false;
        };
        if guard.state.busy {
            return false;
        }
        guard.state.busy = true;
        guard.generation = generation;
        guard.state.muted = muted;
        guard.state.error = None;
        drop(guard);

        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let result = set_process_muted(pid, muted);
            if let Ok(mut guard) = shared.lock() {
                guard.state.busy = false;
                if guard.generation != generation {
                    return;
                }
                match result {
                    Ok(count) => {
                        guard.state.muted = muted;
                        guard.state.stream_count = count;
                        guard.state.error = None;
                        guard.applied_generation = generation;
                        guard.applied_ok = true;
                    }
                    Err(err) => {
                        guard.state.error = Some(err);
                        guard.applied_generation = generation;
                        guard.applied_ok = false;
                    }
                }
            }
        });
        true
    }

    fn spawn_query(&self, pid: i32, generation: u64) -> bool {
        let Ok(mut guard) = self.shared.lock() else {
            return false;
        };
        if guard.state.busy {
            return false;
        }
        guard.state.busy = true;
        drop(guard);

        let shared = Arc::clone(&self.shared);
        std::thread::spawn(move || {
            let result = query_process_streams(pid);
            if let Ok(mut guard) = shared.lock() {
                guard.state.busy = false;
                if guard.generation != generation {
                    return;
                }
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
        true
    }
}

/// Parses `pactl list clients` output and returns a map from client id to PID.
/// Prefers `application.process.id` over `pipewire.sec.pid` so PulseAudio
/// clients bridged through `pipewire-pulse` resolve to their real PID.
pub fn parse_pactl_clients(output: &str) -> HashMap<u32, i32> {
    let mut results = HashMap::new();
    let mut current_id: Option<u32> = None;
    let mut current_app_pid: Option<i32> = None;
    let mut current_sec_pid: Option<i32> = None;

    let flush = |id: Option<u32>,
                 app_pid: Option<i32>,
                 sec_pid: Option<i32>,
                 out: &mut HashMap<u32, i32>| {
        if let (Some(id), Some(pid)) = (id, app_pid.or(sec_pid)) {
            out.insert(id, pid);
        }
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Client #") {
            flush(current_id, current_app_pid, current_sec_pid, &mut results);
            current_id = rest.trim().parse::<u32>().ok();
            current_app_pid = None;
            current_sec_pid = None;
        } else if let Some(val) = trimmed.strip_prefix("application.process.id =") {
            current_app_pid = val.trim().trim_matches('"').parse::<i32>().ok();
        } else if let Some(val) = trimmed.strip_prefix("pipewire.sec.pid =") {
            current_sec_pid = val.trim().trim_matches('"').parse::<i32>().ok();
        }
    }
    flush(current_id, current_app_pid, current_sec_pid, &mut results);
    results
}

/// Parses `pactl list sink-inputs` output and returns `(sink_input_id, muted)`
/// for every stream owned by `pid`.
pub fn parse_pactl_sink_inputs(output: &str, pid: i32) -> Vec<(u32, bool)> {
    parse_pactl_sink_inputs_with_clients(output, &HashMap::new(), pid)
}

/// Parses `pactl list sink-inputs` output using `clients` (from
/// `parse_pactl_clients`) to resolve PIDs for native PipeWire sink inputs that
/// omit `application.process.id` on the sink input itself.
pub fn parse_pactl_sink_inputs_with_clients(
    output: &str,
    clients: &HashMap<u32, i32>,
    pid: i32,
) -> Vec<(u32, bool)> {
    let mut results = Vec::new();
    let mut current_id: Option<u32> = None;
    let mut current_client: Option<u32> = None;
    let mut current_muted = false;
    let mut current_app_pid: Option<i32> = None;
    let mut current_sec_pid: Option<i32> = None;

    let flush = |id: Option<u32>,
                 client: Option<u32>,
                 muted: bool,
                 app_pid: Option<i32>,
                 sec_pid: Option<i32>,
                 out: &mut Vec<(u32, bool)>| {
        let resolved_pid = app_pid
            .or_else(|| client.and_then(|cid| clients.get(&cid).copied()))
            .or(sec_pid);
        if let (Some(id), Some(spid)) = (id, resolved_pid)
            && spid == pid
        {
            out.push((id, muted));
        }
    };

    for line in output.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Sink Input #") {
            flush(
                current_id,
                current_client,
                current_muted,
                current_app_pid,
                current_sec_pid,
                &mut results,
            );
            current_id = rest.trim().parse::<u32>().ok();
            current_client = None;
            current_muted = false;
            current_app_pid = None;
            current_sec_pid = None;
        } else if let Some(val) = trimmed.strip_prefix("Client:") {
            current_client = val.trim().parse::<u32>().ok();
        } else if let Some(val) = trimmed.strip_prefix("Mute:") {
            current_muted = val.trim().eq_ignore_ascii_case("yes");
        } else if let Some(val) = trimmed.strip_prefix("application.process.id =") {
            current_app_pid = val.trim().trim_matches('"').parse::<i32>().ok();
        } else if let Some(val) = trimmed.strip_prefix("pipewire.sec.pid =") {
            current_sec_pid = val.trim().trim_matches('"').parse::<i32>().ok();
        }
    }
    flush(
        current_id,
        current_client,
        current_muted,
        current_app_pid,
        current_sec_pid,
        &mut results,
    );
    results
}

#[cfg(any(target_os = "linux", test))]
fn sink_inputs_need_clients(output: &str) -> bool {
    let mut has_id = false;
    let mut has_client = false;
    let mut has_app_pid = false;
    for line in output.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("Sink Input #") {
            if has_id && has_client && !has_app_pid {
                return true;
            }
            has_id = true;
            has_client = false;
            has_app_pid = false;
        } else if trimmed.starts_with("Client:") {
            has_client = true;
        } else if trimmed.starts_with("application.process.id =") {
            has_app_pid = true;
        }
    }
    has_id && has_client && !has_app_pid
}

#[cfg(target_os = "linux")]
fn run_pactl_list(kind: &str) -> Result<String, String> {
    let output = std::process::Command::new("pactl")
        .args(["list", kind])
        .output()
        .map_err(|e| format!("pactl unavailable: {e}"))?;
    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(format!("pactl failed: {}", stderr.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

#[cfg(target_os = "linux")]
fn query_process_streams(pid: i32) -> Result<Vec<(u32, bool)>, String> {
    let sink_inputs = run_pactl_list("sink-inputs")?;
    let clients = if sink_inputs_need_clients(&sink_inputs) {
        parse_pactl_clients(&run_pactl_list("clients")?)
    } else {
        HashMap::new()
    };
    Ok(parse_pactl_sink_inputs_with_clients(
        &sink_inputs,
        &clients,
        pid,
    ))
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

    #[test]
    fn resolves_pipewire_sink_inputs_via_client_pid() {
        let clients_output = r#"Client #144
	Driver: PipeWire
	Properties:
		pipewire.sec.pid = "2374"
		application.process.id = "9398"
		application.name = "pactl"

Client #140929
	Driver: PipeWire
	Properties:
		pipewire.sec.pid = "4027582"
		application.name = "DC Universe Online"
		application.process.id = "4027582"

Client #144858
	Driver: PipeWire
	Properties:
		pipewire.sec.pid = "2209878"
		application.name = "PipeWire ALSA [resolve]"
"#;
        let sink_inputs = r#"Sink Input #140931
	Driver: PipeWire
	Client: 140929
	Mute: yes
	Properties:
		application.name = "DC Universe Online"
		client.id = "183"

Sink Input #140954
	Driver: PipeWire
	Client: 140929
	Mute: no
	Properties:
		application.name = "DC Universe Online"
		client.id = "183"

Sink Input #144859
	Driver: PipeWire
	Client: 144858
	Mute: no
	Properties:
		application.name = "PipeWire ALSA [resolve]"
"#;
        let clients = parse_pactl_clients(clients_output);
        assert_eq!(clients.get(&144), Some(&9398));
        assert_eq!(clients.get(&140929), Some(&4027582));
        assert_eq!(clients.get(&144858), Some(&2209878));
        assert!(sink_inputs_need_clients(sink_inputs));
        assert_eq!(
            parse_pactl_sink_inputs_with_clients(sink_inputs, &clients, 4027582),
            vec![(140931, true), (140954, false)]
        );
        assert_eq!(
            parse_pactl_sink_inputs_with_clients(sink_inputs, &clients, 2209878),
            vec![(144859, false)]
        );
        assert!(parse_pactl_sink_inputs_with_clients(sink_inputs, &clients, 2374).is_empty());
    }

    #[test]
    fn toggle_unmute_is_queued_when_busy_and_clears_after_success() {
        let mut controller = AudioController::new();
        controller.last_pid = Some(4027582);
        {
            let mut guard = controller.shared.lock().unwrap();
            guard.state.busy = true;
            guard.state.muted = true;
        }

        // Click unmute while a background query is in flight.
        controller.toggle(4027582);
        assert_eq!(controller.desired_muted, Some(false));
        assert!(controller.pending_apply);
        assert!(!controller.state().muted);

        // Stale worker finishes; it must not overwrite the newer toggle.
        {
            let mut guard = controller.shared.lock().unwrap();
            guard.state.busy = false;
            guard.state.muted = false;
            guard.applied_generation = controller.desired_generation;
            guard.applied_ok = true;
        }
        // Pending apply still waits until it actually runs; once busy clears
        // in poll(), spawn_apply would run. Simulate completion directly after
        // clearing pending_apply to verify desired_muted resets on success.
        controller.pending_apply = false;
        controller.poll(Some(4027582));
        assert_eq!(controller.desired_muted, None);
    }

    #[test]
    fn sink_inputs_need_clients_is_false_when_all_have_app_pid() {
        let sample = r#"Sink Input #1
	Client: 10
	Mute: no
	Properties:
		application.process.id = "1234"
"#;
        assert!(!sink_inputs_need_clients(sample));
    }
}
