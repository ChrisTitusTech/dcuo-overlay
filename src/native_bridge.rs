//! Owned helper process transport. No game calls or keyboard events here.
use crate::{combat, native_bridge_protocol as wire};
use std::{
    io::{BufRead, BufReader, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::mpsc::{self, Receiver},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NativeActionResult {
    Completed,
    Guarded(String),
}
fn action_reply(
    outcome: wire::Outcome,
    expected: wire::Outcome,
    reason: String,
) -> Result<NativeActionResult, String> {
    if outcome == expected {
        Ok(NativeActionResult::Completed)
    } else if outcome == wire::Outcome::Guarded {
        Ok(NativeActionResult::Guarded(reason))
    } else {
        Err(format!(
            "Native cast blocked: {reason}; invocation outcome not proven"
        ))
    }
}
pub struct Client {
    child: Child,
    input: ChildStdin,
    replies: Receiver<Result<wire::Reply, String>>,
    reader: Option<JoinHandle<()>>,
    identity: wire::Identity,
    host: wire::HostIdentity,
    sequence: u64,
    clock: (u64, Instant),
    experimental: bool,
    permissions_revoked: bool,
}
fn packet(reader: &mut impl BufRead) -> Result<Option<wire::Reply>, String> {
    use std::io::Read;
    let mut bytes = Vec::new();
    let count = reader
        .take((wire::MAX_PACKET + 2) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|e| e.to_string())?;
    if count == 0 {
        return Ok(None);
    }
    if bytes.last() != Some(&b'\n') || bytes.len() > wire::MAX_PACKET + 1 {
        return Err("Native helper reply exceeds bound".into());
    }
    bytes.pop();
    wire::decode(&bytes).map(Some)
}
fn helper_paths() -> Result<(PathBuf, PathBuf), String> {
    let dir = std::env::var_os("DCUO_NATIVE_BRIDGE_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            std::env::current_exe()
                .ok()
                .and_then(|p| p.parent()?.parent().map(Path::to_path_buf))
                .unwrap_or_default()
                .join("libexec/dcuo-companion/native")
        });
    // Local deployment selects one immutable, tested helper pair atomically.
    // Resolve the directory once so host and DLL cannot follow different links.
    let current = dir.join("current");
    let dir = if current.symlink_metadata().is_ok() {
        current
    } else {
        dir
    };
    let dir = dir
        .canonicalize()
        .map_err(|e| format!("Native helper directory unavailable: {e}"))?;
    let host = dir.join("dcuo-native-host.exe");
    let dll = dir.join(format!("dcuo_native_bridge_v{}.dll", wire::VERSION));
    if !host.is_file() || !dll.is_file() {
        return Err("Native ability helpers are not installed".into());
    }
    Ok((
        host.canonicalize().map_err(|e| e.to_string())?,
        dll.canonicalize().map_err(|e| e.to_string())?,
    ))
}
#[cfg(target_os = "linux")]
fn command(
    binding: &combat::Binding,
    host: &Path,
    dll: &Path,
    targeting: bool,
    experimental: bool,
) -> Result<(Command, u64), String> {
    let pid = i32::try_from(binding.pid).map_err(|_| "Invalid game PID")?;
    let candidate = crate::process::candidate(pid).map_err(|e| e.to_string())?;
    if candidate.identity.start_ticks != binding.process_start {
        return Err("Selected process changed".into());
    }
    // The managed desktop window may be a gamescope wrapper. Native background
    // execution still binds that window's identity and Wine's own exact XID.
    crate::broker_hotkey::selected_window(pid)?;
    let loader = std::fs::read_link(format!("/proc/{pid}/exe")).map_err(|e| e.to_string())?;
    let parent = loader.parent().ok_or("Missing selected Wine directory")?;
    let wine = if parent.join("wine64").is_file() {
        parent.join("wine64")
    } else {
        parent.join("wine")
    };
    if !wine.is_file() {
        return Err("Selected game's Wine loader unavailable".into());
    }
    use std::io::Read;
    let mut bytes = Vec::new();
    std::fs::File::open(format!("/proc/{pid}/environ"))
        .map_err(|e| e.to_string())?
        .take(crate::process::MAX_PROC_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > crate::process::MAX_PROC_BYTES as usize {
        return Err("Game environment exceeds bound".into());
    }
    let mut selected = std::collections::HashMap::new();
    for entry in bytes.split(|b| *b == 0) {
        let Some(index) = entry.iter().position(|b| *b == b'=') else {
            continue;
        };
        let key = std::str::from_utf8(&entry[..index]).map_err(|_| "Invalid environment key")?;
        if [
            "WINEPREFIX",
            "WINESERVER",
            "LD_LIBRARY_PATH",
            "STEAM_COMPAT_DATA_PATH",
            "STEAM_COMPAT_CLIENT_INSTALL_PATH",
            "DISPLAY",
            "XAUTHORITY",
            "WINEDLLPATH",
            "WINEESYNC",
            "WINEFSYNC",
            "WINENTSYNC",
        ]
        .contains(&key)
        {
            use std::os::unix::ffi::OsStrExt;
            selected.insert(
                key.to_owned(),
                std::ffi::OsStr::from_bytes(&entry[index + 1..]).to_os_string(),
            );
        }
    }
    if let Some(authority) = selected.get_mut("XAUTHORITY") {
        let path = PathBuf::from(&*authority);
        if !path.is_file() && path.is_absolute() {
            let visible = PathBuf::from(format!("/proc/{pid}/root"))
                .join(path.strip_prefix("/").map_err(|e| e.to_string())?);
            if !visible.is_file() {
                return Err("Selected game's X11 authority is unavailable".into());
            }
            *authority = visible.into_os_string();
        }
    }
    let display = selected
        .get("DISPLAY")
        .and_then(|s| s.to_str())
        .ok_or("Selected game's X11 display is unknown")?;
    let authority = selected.get("XAUTHORITY").map(Path::new);
    let xid = selected_game_window(pid, display, authority)?;
    let prefix = selected
        .get("WINEPREFIX")
        .map(PathBuf::from)
        .or_else(|| {
            selected
                .get("STEAM_COMPAT_DATA_PATH")
                .map(|p| PathBuf::from(p).join("pfx"))
        })
        .ok_or("Selected game's Wine prefix is unknown")?;
    if !prefix.is_dir() {
        return Err("Selected Wine prefix is unavailable".into());
    }
    let zroot = std::fs::read_link(prefix.join("dosdevices/z:"))
        .map_err(|_| "Native bridge requires a proven Wine Z: root mapping")?;
    if zroot != Path::new("/") {
        return Err("Unsupported Wine Z: mapping".into());
    }
    let windows_dll = format!("Z:{}", dll.to_string_lossy().replace('/', "\\"));
    let mut command = Command::new(wine);
    command
        .envs(selected)
        .env("WINEPREFIX", prefix)
        .env("WINEDEBUG", "-all");
    command
        .arg(host)
        .args(["--dll", &windows_dll, "--xid", &xid.to_string()]);
    if crate::native_game::PAIR_LIFETIME_PROVEN {
        command.arg("--enable-casts");
    }
    if targeting {
        command.arg("--enable-targeting");
    }
    if experimental {
        command.args([
            "--enable-casts",
            "--experimental-ability-pair",
            "--allow-background",
            "--enable-activity",
        ]);
    }
    Ok((command, xid))
}
#[cfg(target_os = "linux")]
fn selected_game_window(pid: i32, display: &str, authority: Option<&Path>) -> Result<u64, String> {
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt, MapState},
    };
    let (connection, screen) = crate::native_x11::connect(display, authority)?;
    let root = connection.setup().roots[screen].root;
    let windows = connection
        .query_tree(root)
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .children;
    if windows.len() > 4096 {
        return Err("Selected-game X11 window list exceeds bound".into());
    }
    let atom = connection
        .intern_atom(true, b"_NET_WM_PID")
        .map_err(|e| e.to_string())?
        .reply()
        .map_err(|e| e.to_string())?
        .atom;
    if atom == 0 {
        return Err("Selected-game X11 owner property unavailable".into());
    }
    let mut matches = Vec::new();
    for window in windows {
        let owner = connection
            .get_property(false, window, atom, AtomEnum::CARDINAL, 0, 1)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        if owner.format != 32 || owner.bytes_after != 0 || owner.value != (pid as u32).to_ne_bytes()
        {
            continue;
        }
        let attributes = connection
            .get_window_attributes(window)
            .map_err(|e| e.to_string())?
            .reply()
            .map_err(|e| e.to_string())?;
        if attributes.map_state == MapState::VIEWABLE {
            matches.push(window);
        }
    }
    if matches.len() != 1 {
        return Err("Expected one visible X11 window owned by the selected game process".into());
    }
    Ok(u64::from(matches[0]))
}
#[cfg(target_os = "windows")]
fn command(
    binding: &combat::Binding,
    host: &Path,
    dll: &Path,
    targeting: bool,
    experimental: bool,
) -> Result<(Command, u64), String> {
    let mut command = Command::new(host);
    command.args([
        "--dll",
        &dll.to_string_lossy(),
        "--pid",
        &binding.pid.to_string(),
    ]);
    if crate::native_game::PAIR_LIFETIME_PROVEN {
        command.arg("--enable-casts");
    }
    if targeting {
        command.arg("--enable-targeting");
    }
    if experimental {
        command.args([
            "--enable-casts",
            "--experimental-ability-pair",
            "--allow-background",
            "--enable-activity",
        ]);
    }
    Ok((command, 0))
}
impl Client {
    pub fn connect(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, false, false, cancelled)
    }
    pub fn connect_targeting(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, true, false, cancelled)
    }
    pub(crate) fn connect_experimental(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, true, true, cancelled)
    }
    fn connect_mode(
        binding: &combat::Binding,
        targeting: bool,
        experimental: bool,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        let (host, dll) = helper_paths()?;
        let (mut command, xid) = command(binding, &host, &dll, targeting, experimental)?;
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|e| format!("Cannot start native helper: {e}"))?;
        let input = child
            .stdin
            .take()
            .ok_or("Native helper stdin unavailable")?;
        let output = child
            .stdout
            .take()
            .ok_or("Native helper stdout unavailable")?;
        let (sender, replies) = mpsc::sync_channel(16);
        let reader = thread::spawn(move || {
            let mut output = BufReader::new(output);
            loop {
                match packet(&mut output) {
                    Ok(Some(reply)) => {
                        if sender.try_send(Ok(reply)).is_err() {
                            break;
                        }
                    }
                    Ok(None) => break,
                    Err(error) => {
                        let _ = sender.try_send(Err(error));
                        break;
                    }
                }
            }
        });
        let deadline = Instant::now() + Duration::from_secs(8);
        let hello = loop {
            if cancelled() || Instant::now() >= deadline {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                return Err("Native bridge startup cancelled or timed out".into());
            }
            match replies.recv_timeout(Duration::from_millis(10)) {
                Ok(reply) => break reply,
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => {
                    let _ = child.kill();
                    let _ = child.wait();
                    let _ = reader.join();
                    return Err("Native helper exited during startup".into());
                }
            }
        };
        let result = (|| {
            let hello = hello?;
            hello.validate(0)?;
            let host = hello
                .host
                .filter(|h| h.process_id != 0 && h.created != 0)
                .ok_or("Native host lifetime identity missing")?;
            let identity = hello.identity.ok_or("Native helper identity missing")?;
            if identity.process_id == 0
                || identity.thread_id == 0
                || identity.created == 0
                || identity.hwnd == 0
                || identity.mode
                    != if crate::native_game::PAIR_LIFETIME_PROVEN || targeting || experimental {
                        wire::MODE_GAME
                    } else {
                        wire::MODE_OBSERVE
                    }
                || (xid != 0 && identity.xid != xid)
            {
                return Err("Native helper selected a different process/window".into());
            }
            #[cfg(windows)]
            if identity.process_id != binding.pid || identity.created != binding.process_start {
                return Err("Native helper process creation mismatch".into());
            }
            let selected =
                crate::process::identity(binding.pid as i32).map_err(|e| e.to_string())?;
            if selected.start_ticks != binding.process_start {
                return Err("Selected game process changed during native startup".into());
            }
            Ok((identity, host, hello.tick))
        })();
        match result {
            Ok((identity, host, tick)) => {
                if std::env::var_os("DCUO_NATIVE_TRACE").is_some() {
                    eprintln!(
                        "native host: pid={} created={}",
                        host.process_id, host.created
                    );
                }
                let mut client = Self {
                    child,
                    input,
                    replies,
                    reader: Some(reader),
                    identity,
                    host,
                    sequence: 0,
                    clock: (tick, Instant::now()),
                    experimental,
                    permissions_revoked: false,
                };
                client.observe_ready(&mut cancelled)?;
                Ok(client)
            }
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = reader.join();
                Err(error)
            }
        }
    }
    fn send(&mut self, command: wire::Command) -> Result<u64, String> {
        if matches!(command, wire::Command::Stop | wire::Command::Shutdown) {
            self.permissions_revoked = true;
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("Native request sequence exhausted")?;
        let request = wire::Request {
            version: wire::VERSION,
            sequence: self.sequence,
            cancel_epoch: 0,
            command,
        };
        let mut bytes = wire::encode(&request)?;
        bytes.push(b'\n');
        self.input
            .write_all(&bytes)
            .and_then(|_| self.input.flush())
            .map_err(|e| format!("Native helper write failed: {e}"))?;
        Ok(self.sequence)
    }
    fn observe_ready(&mut self, mut cancelled: impl FnMut() -> bool) -> Result<(), String> {
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            let sequence = self.send(wire::Command::Observe)?;
            loop {
                if cancelled() || Instant::now() >= deadline {
                    return Err("Native boundary observation cancelled or timed out".into());
                }
                match self.replies.recv_timeout(Duration::from_millis(5)) {
                    Ok(reply) => {
                        let reply = reply?;
                        reply.validate(sequence)?;
                        if reply.identity.as_ref() != Some(&self.identity)
                            || reply.host != Some(self.host)
                        {
                            return Err("Native helper identity changed".into());
                        }
                        self.clock = (reply.tick, Instant::now());
                        if reply.outcome != wire::Outcome::Observed {
                            return Err(format!("Native observation failed: {}", reply.reason));
                        }
                        let proof = reply.proof.ok_or("Native thread proof missing")?;
                        if proof.process_id != self.identity.process_id
                            || proof.callback_thread != self.identity.thread_id
                            || proof.callback_thread != proof.main_thread
                        {
                            return Err(
                                "Game window thread is not the proven main-loop thread".into()
                            );
                        }
                        if proof.top_level && proof.vm_depth == 0 {
                            return Ok(());
                        }
                        break;
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(_) => return Err("Native helper disconnected during observation".into()),
                }
            }
        }
        Err("No safe native main-loop boundary observed".into())
    }
    pub fn stop(&mut self) {
        let _ = self.send(wire::Command::Stop);
    }
    pub(crate) fn host_identity(&self) -> wire::HostIdentity {
        self.host
    }
    pub(crate) fn needs_reconnect(&self) -> bool {
        self.permissions_revoked
    }
    fn context(binding: &combat::Binding) -> wire::GameContext {
        wire::GameContext {
            session: binding.session,
            generation: binding.context_generation,
            world: binding.world,
            pawn: binding.pawn,
            owner: binding.owner,
            target: 0,
            target_id: 0,
            target_index: 0,
        }
    }
    pub(crate) fn recover(
        &mut self,
        binding: &combat::Binding,
        retired: wire::HostIdentity,
        slots: &[wire::Slot],
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<NativeActionResult, String> {
        if !self.experimental || cancelled() {
            return Ok(NativeActionResult::Guarded(
                "Native recovery cancelled".into(),
            ));
        }
        let expires = Instant::now() + Duration::from_millis(400);
        let deadline_tick = self
            .clock
            .0
            .checked_add(expires.duration_since(self.clock.1).as_millis() as u64)
            .and_then(|t| t.checked_sub(2))
            .ok_or("Native recovery deadline overflow")?;
        let sequence = self.send(wire::Command::Recover {
            recovery: wire::Recovery {
                context: Self::context(binding),
                retired,
                slots: slots.to_vec(),
                deadline_tick,
            },
        })?;
        self.await_action(sequence, wire::Outcome::Recovered, expires, &mut cancelled)
    }
    /// Dispatch expiry cancels further execution, but does not erase a result
    /// already executing on the game thread. Drain its typed acknowledgement
    /// independently; a Stop acknowledgement is not the action's result.
    fn await_action(
        &mut self,
        sequence: u64,
        expected: wire::Outcome,
        expires: Instant,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<NativeActionResult, String> {
        let acknowledgement_deadline = Instant::now() + Duration::from_secs(3);
        let mut stop_sequence = None;
        loop {
            if stop_sequence.is_none() && (cancelled() || Instant::now() >= expires) {
                stop_sequence = Some(self.send(wire::Command::Stop)?);
            }
            if Instant::now() >= acknowledgement_deadline {
                return Err("Native acknowledgement timed out; outcome unknown".into());
            }
            match self.replies.recv_timeout(Duration::from_millis(5)) {
                Ok(reply) => {
                    let reply = reply?;
                    reply.validate(reply.sequence)?;
                    if reply.identity.as_ref() != Some(&self.identity)
                        || reply.host != Some(self.host)
                    {
                        return Err("Native helper lifetime identity changed".into());
                    }
                    if Some(reply.sequence) == stop_sequence
                        && reply.outcome == wire::Outcome::Stopped
                    {
                        continue;
                    }
                    if reply.sequence < sequence {
                        // A prior Stop response may follow its action result.
                        if reply.outcome == wire::Outcome::Stopped {
                            continue;
                        }
                        return Err("Unexpected earlier native action result".into());
                    }
                    reply.validate(sequence)?;
                    self.clock = (reply.tick, Instant::now());
                    if std::env::var_os("DCUO_NATIVE_TRACE").is_some() {
                        eprintln!("native reply: {}", reply.reason);
                    }
                    return action_reply(reply.outcome, expected, reply.reason);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(_) => return Err("Native helper disconnected; outcome unknown".into()),
            }
        }
    }
    pub(crate) fn activity(
        &mut self,
        binding: &combat::Binding,
        source_expires_at: Instant,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<NativeActionResult, String> {
        if !self.experimental || cancelled() {
            return Ok(NativeActionResult::Guarded(
                "Native activity is not enabled or was cancelled".into(),
            ));
        }
        let now = Instant::now();
        let expires_at = source_expires_at.min(now + Duration::from_millis(400));
        if expires_at <= now {
            return Ok(NativeActionResult::Guarded(
                "Native activity observation expired".into(),
            ));
        }
        let Some(deadline_tick) = self
            .clock
            .0
            .checked_add(expires_at.duration_since(self.clock.1).as_millis() as u64)
            .and_then(|t| t.checked_sub(2))
        else {
            return Ok(NativeActionResult::Guarded(
                "Native activity deadline overflow".into(),
            ));
        };
        let sequence = self.send(wire::Command::Activity {
            activity: wire::Activity {
                context: wire::GameContext {
                    session: binding.session,
                    generation: binding.context_generation,
                    world: binding.world,
                    pawn: binding.pawn,
                    owner: binding.owner,
                    target: 0,
                    target_id: 0,
                    target_index: 0,
                },
                deadline_tick,
            },
        })?;
        self.await_action(
            sequence,
            wire::Outcome::ActivityRecorded,
            expires_at,
            &mut cancelled,
        )
    }

    pub fn cast(
        &mut self,
        config: &combat::Config,
        intent: &combat::Intent,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<NativeActionResult, String> {
        if !crate::native_game::PAIR_LIFETIME_PROVEN && !self.experimental {
            return Ok(NativeActionResult::Guarded(
                "Native activation blocked: lifetime/release contract unvalidated".into(),
            ));
        }
        self.request_action(config, intent, false, false, &mut cancelled)
    }
    pub fn select_target(
        &mut self,
        config: &combat::Config,
        intent: &combat::Intent,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<NativeActionResult, String> {
        if !config.auto_target {
            return Ok(NativeActionResult::Guarded(
                "Automatic target selection is disabled".into(),
            ));
        }
        self.request_action(config, intent, true, false, &mut cancelled)
    }
    #[cfg(test)]
    fn check_cast(
        &mut self,
        config: &combat::Config,
        intent: &combat::Intent,
        cancelled: impl FnMut() -> bool,
    ) -> Result<(), String> {
        match self.request_action(config, intent, false, true, cancelled)? {
            NativeActionResult::Completed => Ok(()),
            NativeActionResult::Guarded(reason) => Err(reason),
        }
    }
    fn request_action(
        &mut self,
        config: &combat::Config,
        intent: &combat::Intent,
        selecting: bool,
        checking: bool,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<NativeActionResult, String> {
        let command = (|| {
            let target = intent
                .target
                .ok_or("Native cast requires a selected target")?;
            let slot = match intent.action.kind {
                combat::ActionKind::Ability(2) => wire::Slot::Two,
                combat::ActionKind::Ability(3) => wire::Slot::Three,
                _ => return Err("Native executor supports ability slots 2/3 only".into()),
            };
            let remaining = intent
                .expires_at
                .checked_duration_since(self.clock.1)
                .ok_or("Native intent expired")?;
            let deadline_tick = self
                .clock
                .0
                .checked_add(remaining.as_millis() as u64)
                .and_then(|t| t.checked_sub(2))
                .ok_or("Native deadline overflow")?;
            if cancelled() {
                return Err("Native request cancelled".into());
            }
            let b = &intent.binding;
            let cast = wire::Cast {
                slot,
                context: wire::GameContext {
                    session: b.session,
                    generation: b.context_generation,
                    world: b.world,
                    pawn: b.pawn,
                    owner: b.owner,
                    target: target.lifetime,
                    target_id: target.object_id,
                    target_index: target.object_index,
                },
                config: config.clone(),
                rule_id: intent.rule_id,
                deadline_tick,
            };
            Ok::<_, String>(if checking {
                wire::Command::Check { cast }
            } else if selecting {
                wire::Command::SelectTarget { cast }
            } else {
                wire::Command::Cast { cast }
            })
        })();
        let command = match command {
            Ok(command) => command,
            Err(reason) => return Ok(NativeActionResult::Guarded(reason)),
        };
        let sequence = self.send(command)?;
        let expected = if checking {
            wire::Outcome::Observed
        } else if selecting {
            wire::Outcome::TargetSelected
        } else {
            wire::Outcome::EventsDispatched
        };
        self.await_action(sequence, expected, intent.expires_at, &mut cancelled)
    }
}
impl Drop for Client {
    fn drop(&mut self) {
        let _ = self.send(wire::Command::Shutdown);
        let deadline = Instant::now() + Duration::from_millis(500);
        loop {
            if self.child.try_wait().ok().flatten().is_some() {
                break;
            }
            if Instant::now() >= deadline {
                let _ = self.child.kill();
                break;
            }
            thread::sleep(Duration::from_millis(5));
        }
        let _ = self.child.wait();
        if let Some(reader) = self.reader.take() {
            let _ = reader.join();
        }
    }
}

#[cfg(test)]
mod tests {
    #[cfg(unix)]
    #[test]
    fn late_action_ack_is_drained_after_stop_without_replaying() {
        use super::*;
        // Owned transport fixture, no game or desktop access. Stop replies
        // before the original request to reproduce the actual ordering race.
        let script = r#"
import json, sys, threading, time
version=int(sys.argv[1]); lock=threading.Lock()
identity={'process_id':1,'thread_id':2,'created':3,'hwnd':4,'xid':5,'mode':1}
host={'process_id':6,'created':7}
def emit(seq,outcome):
    with lock:
        print(json.dumps(dict(version=version,sequence=seq,tick=1000,outcome=outcome,reason='owned fixture',proof=None,identity=identity,host=host)),flush=True)
def delayed(seq):
    time.sleep(.15)
    emit(seq,'activity_recorded')
for line in sys.stdin:
    r=json.loads(line); op=r['command']['op']
    if op=='activity': threading.Thread(target=delayed,args=(r['sequence'],)).start()
    elif op=='stop': emit(r['sequence'],'stopped')
    elif op=='shutdown': break
"#;
        let mut child = Command::new("python3")
            .args(["-u", "-c", script, &wire::VERSION.to_string()])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let input = child.stdin.take().unwrap();
        let output = child.stdout.take().unwrap();
        let (sender, replies) = mpsc::sync_channel(16);
        let reader = thread::spawn(move || {
            let mut output = BufReader::new(output);
            while let Ok(Some(reply)) = packet(&mut output) {
                sender.send(Ok(reply)).unwrap();
            }
        });
        let mut client = Client {
            child,
            input,
            replies,
            reader: Some(reader),
            identity: wire::Identity {
                process_id: 1,
                thread_id: 2,
                created: 3,
                hwnd: 4,
                xid: 5,
                mode: wire::MODE_GAME,
            },
            host: wire::HostIdentity {
                process_id: 6,
                created: 7,
            },
            sequence: 0,
            clock: (1000, Instant::now()),
            experimental: true,
            permissions_revoked: false,
        };
        let sequence = client
            .send(wire::Command::Activity {
                activity: wire::Activity {
                    context: wire::GameContext {
                        session: 1,
                        generation: 1,
                        world: 2,
                        pawn: 3,
                        owner: 4,
                        target: 0,
                        target_id: 0,
                        target_index: 0,
                    },
                    deadline_tick: 1050,
                },
            })
            .unwrap();
        assert_eq!(
            client
                .await_action(
                    sequence,
                    wire::Outcome::ActivityRecorded,
                    Instant::now() + Duration::from_millis(30),
                    || false
                )
                .unwrap(),
            NativeActionResult::Completed
        );
        // Exactly one action and one cancellation; no second action/retry.
        assert_eq!(client.sequence, 2);
        assert!(client.needs_reconnect());
    }
    #[test]
    fn explicit_no_invocation_ack_is_required_for_guard_recovery() {
        use super::*;
        let reason = "Dispatch target outside declared range".to_string();
        assert_eq!(
            action_reply(
                wire::Outcome::Guarded,
                wire::Outcome::EventsDispatched,
                reason.clone()
            )
            .unwrap(),
            NativeActionResult::Guarded(reason.clone())
        );
        // Identical human-readable text is not proof that a rejected request
        // invoked nothing (e.g. replay/partial invocation/failed release).
        assert!(
            action_reply(
                wire::Outcome::Rejected,
                wire::Outcome::EventsDispatched,
                reason.clone()
            )
            .is_err()
        );
        assert_eq!(
            action_reply(
                wire::Outcome::EventsDispatched,
                wire::Outcome::EventsDispatched,
                reason
            )
            .unwrap(),
            NativeActionResult::Completed
        );
    }

    use super::*;
    #[test]
    fn output_is_bounded_and_requires_a_complete_record() {
        assert!(packet(&mut std::io::Cursor::new(vec![b'x'; wire::MAX_PACKET + 2])).is_err());
        assert!(packet(&mut std::io::Cursor::new(b"{}".to_vec())).is_err());
        assert!(
            packet(&mut std::io::Cursor::new(Vec::<u8>::new()))
                .unwrap()
                .is_none()
        );
    }
    #[test]
    #[ignore = "explicit selected-game observation only; requires installed optimized helpers"]
    fn selected_game_observation_without_ability_events() {
        let pid: i32 = std::env::var("DCUO_NATIVE_TEST_PID")
            .expect("Explicit selected game PID required")
            .parse()
            .unwrap();
        let selected = crate::process::candidate(pid).unwrap();
        assert_eq!(
            crate::process::executable_metadata(&selected)
                .unwrap()
                .sha256,
            crate::native::PROFILE_ID
        );
        let binding = combat::Binding {
            pid: pid as u32,
            process_start: selected.identity.start_ticks,
            build: crate::native::PROFILE_ID.into(),
            profile: crate::native::COMBAT_ACTION_PROFILE.into(),
            session: 0,
            world: 0,
            owner: 0,
            pawn: 0,
            context_generation: 0,
        };
        // Connection requests only Observe and Drop requests Shutdown. No combat
        // snapshot or intent is constructed, and cast permission remains off.
        let client = Client::connect(&binding, || false).unwrap();
        assert_eq!(client.identity.mode, wire::MODE_OBSERVE);
        drop(client);
    }
    #[test]
    #[ignore = "explicit live hostile-target selection; no ability events"]
    fn select_one_live_hostile_target_without_casting() {
        let pid: i32 = std::env::var("DCUO_NATIVE_TEST_PID")
            .expect("Explicit game PID required")
            .parse()
            .unwrap();
        let selected = crate::process::candidate(pid).unwrap();
        assert_eq!(
            crate::process::executable_metadata(&selected)
                .unwrap()
                .sha256,
            crate::native::PROFILE_ID
        );
        let binding = combat::Binding {
            pid: pid as u32,
            process_start: selected.identity.start_ticks,
            build: crate::native::PROFILE_ID.into(),
            profile: crate::native::COMBAT_ACTION_PROFILE.into(),
            session: 0,
            world: 0,
            owner: 0,
            pawn: 0,
            context_generation: 0,
        };
        let mut client = Client::connect_targeting(&binding, || false).unwrap();
        let mut reader = crate::native::Reader::new(pid).unwrap();
        reader.set_combat_enabled(true);
        let mut config = combat::Config::ability_test();
        config.intent_ttl_ms = 450;
        let mut confirmed = false;
        for _ in 0..40 {
            let sample = reader.sample().unwrap();
            let Some(snapshot) = sample.combat else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            if snapshot.player.current_target.is_some() {
                panic!("A target is already selected; preserving it without selection");
            }
            let Some(intent) =
                crate::combat_targeting::candidate(&config, &snapshot, Instant::now()).unwrap()
            else {
                thread::sleep(Duration::from_millis(100));
                continue;
            };
            let result = client
                .select_target(&config, &intent, || {
                    crate::broker_hotkey::session_focused(pid).is_err()
                })
                .unwrap();
            assert_eq!(
                result,
                NativeActionResult::Completed,
                "No target event occurred"
            );
            for _ in 0..10 {
                thread::sleep(Duration::from_millis(100));
                let after = reader.sample().unwrap();
                if after
                    .combat
                    .as_ref()
                    .and_then(|s| s.player.current_target.as_ref())
                    .is_some_and(|field| Some(field.value) == intent.target)
                {
                    confirmed = true;
                    break;
                }
            }
            break; // Acknowledged/unknown request is never retried.
        }
        drop(client);
        assert!(
            confirmed,
            "Original target-selection event was not confirmed"
        );
        println!(
            "Native hostile NPC selection confirmed by fresh observation; no abilities invoked"
        );
    }
    #[test]
    #[ignore = "one explicitly authorized experimental native cast, then require cooldown evidence"]
    fn experimental_one_live_cast_requires_release_and_cooldown() {
        let pid: i32 = std::env::var("DCUO_NATIVE_TEST_PID")
            .expect("Explicit game PID required")
            .parse()
            .unwrap();
        assert_eq!(
            std::env::var("DCUO_EXPERIMENTAL_CAST_CONSENT").as_deref(),
            Ok("session-only")
        );
        let candidate = crate::process::candidate(pid).unwrap();
        assert_eq!(
            crate::process::executable_metadata(&candidate)
                .unwrap()
                .sha256,
            crate::native::PROFILE_ID
        );
        let binding = combat::Binding {
            pid: pid as u32,
            process_start: candidate.identity.start_ticks,
            build: crate::native::PROFILE_ID.into(),
            profile: crate::native::COMBAT_ACTION_PROFILE.into(),
            session: 0,
            world: 0,
            owner: 0,
            pawn: 0,
            context_generation: 0,
        };
        let mut client = Client::connect_experimental(&binding, || false).unwrap();
        let mut reader = crate::native::Reader::new(pid).unwrap();
        reader.set_combat_enabled(true);
        let mut config = combat::Config::ability_test();
        config.intent_ttl_ms = 450;
        config
            .rules
            .retain(|r| r.action.kind == combat::ActionKind::Ability(2));
        let mut intent = None;
        for _ in 0..40 {
            let sample = reader.sample().unwrap();
            if let Some(s) = sample.combat
                && let Some(i) = combat::Evaluator::default()
                    .evaluate(&config, &s, Instant::now())
                    .intent
            {
                intent = Some(i);
                break;
            }
            thread::sleep(Duration::from_millis(100));
        }
        let intent = intent.expect("No fresh eligible hostile target/readiness; no cast requested");
        client
            .check_cast(&config, &intent, || {
                crate::broker_hotkey::session_focused(pid).is_err()
            })
            .expect("Native preflight failed; no ability invoked");
        println!("Native preflight passed; requesting exactly one experimental slot 2 pair");
        let result = client
            .cast(&config, &intent, || {
                crate::broker_hotkey::session_focused(pid).is_err()
            })
            .expect("Experimental pair failed or release unconfirmed; STOP");
        assert_eq!(result, NativeActionResult::Completed, "No cast occurred");
        let deadline = Instant::now() + Duration::from_secs(2);
        let mut confirmed = false;
        while Instant::now() < deadline {
            let sample = reader.sample().unwrap();
            if let Some(s) = sample.combat
                && s.player
                    .abilities
                    .iter()
                    .any(|a| a.slot == 2 && a.cooldown_ms.as_ref().is_some_and(|c| c.value > 0))
            {
                confirmed = true;
                break;
            }
            thread::sleep(Duration::from_millis(80));
        }
        client.stop();
        drop(client);
        assert!(
            confirmed,
            "No cooldown change confirmed; stopped without retry"
        );
        println!("Slot 2 native release postcondition and cooldown change confirmed; host stopped");
    }
}
