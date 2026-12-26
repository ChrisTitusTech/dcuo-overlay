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
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MoveActionResult {
    Moved,
    FlightModeActive(String),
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
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConnectionMode {
    Standard,
    Targeting,
    Experimental,
    Activity,
    Camp,
}
impl ConnectionMode {
    fn experimental(self) -> bool {
        matches!(self, Self::Experimental | Self::Activity | Self::Camp)
    }
    fn restricted(self) -> bool {
        matches!(self, Self::Activity | Self::Camp)
    }
    fn movement(self) -> bool {
        matches!(self, Self::Experimental | Self::Camp)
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
    mode: ConnectionMode,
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
fn candidate_helper_dirs(env_dir: Option<PathBuf>, exe_path: Option<&Path>) -> Vec<PathBuf> {
    if let Some(dir) = env_dir {
        return vec![dir];
    }
    let Some(exe_dir) = exe_path.and_then(Path::parent) else {
        return Vec::new();
    };
    let mut dirs = Vec::new();
    // FHS/AppImage/portable tarball layout: <prefix>/bin + <prefix>/libexec/dcuo-companion/native
    if let Some(prefix) = exe_dir.parent() {
        dirs.push(prefix.join("libexec/dcuo-companion/native"));
    }
    // Windows installer / flat portable layout: <dir>/dcuo-companion(.exe) + <dir>/native
    dirs.push(exe_dir.join("native"));
    dirs
}
fn resolve_helper_pair(dirs: &[PathBuf], version: u32) -> Result<(PathBuf, PathBuf), String> {
    let mut last_dir_err = None;
    let mut saw_dir = false;
    for candidate in dirs {
        // Local deployment selects one immutable, tested helper pair atomically.
        // Resolve the directory once so host and DLL cannot follow different links.
        let current = candidate.join("current");
        let dir = if current.symlink_metadata().is_ok() {
            current
        } else {
            candidate.clone()
        };
        let dir = match dir.canonicalize() {
            Ok(dir) => dir,
            Err(e) => {
                last_dir_err = Some(e);
                continue;
            }
        };
        saw_dir = true;
        let host = dir.join("dcuo-native-host.exe");
        let dll = dir.join(format!("dcuo_native_bridge_v{version}.dll"));
        if host.is_file() && dll.is_file() {
            return Ok((
                host.canonicalize().map_err(|e| e.to_string())?,
                dll.canonicalize().map_err(|e| e.to_string())?,
            ));
        }
    }
    if saw_dir {
        Err("Native ability helpers are not installed".into())
    } else if let Some(e) = last_dir_err {
        Err(format!("Native helper directory unavailable: {e}"))
    } else {
        Err("Native ability helpers are not installed".into())
    }
}
fn helper_paths() -> Result<(PathBuf, PathBuf), String> {
    let env_dir = std::env::var_os("DCUO_NATIVE_BRIDGE_DIR").map(PathBuf::from);
    let exe_path = std::env::current_exe().ok();
    let dirs = candidate_helper_dirs(env_dir, exe_path.as_deref());
    resolve_helper_pair(&dirs, wire::VERSION)
}
#[cfg(target_os = "linux")]
fn command(
    binding: &combat::Binding,
    host: &Path,
    dll: &Path,
    mode: ConnectionMode,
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
    configure_permissions(&mut command, mode, crate::native_game::PAIR_LIFETIME_PROVEN);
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
    mode: ConnectionMode,
) -> Result<(Command, u64), String> {
    let mut command = Command::new(host);
    command.args([
        "--dll",
        &dll.to_string_lossy(),
        "--pid",
        &binding.pid.to_string(),
    ]);
    configure_permissions(&mut command, mode, crate::native_game::PAIR_LIFETIME_PROVEN);
    Ok((command, 0))
}
fn configure_permissions(command: &mut Command, mode: ConnectionMode, lifetime_proven: bool) {
    if mode.restricted() {
        command.args([
            "--experimental-ability-pair",
            "--allow-background",
            "--enable-activity",
        ]);
        if mode == ConnectionMode::Camp {
            command.args(["--camp-only", "--enable-movement"]);
        }
        return;
    }
    if lifetime_proven {
        command.arg("--enable-casts");
    }
    if matches!(
        mode,
        ConnectionMode::Targeting | ConnectionMode::Experimental
    ) {
        command.arg("--enable-targeting");
    }
    if mode == ConnectionMode::Experimental {
        command.args([
            "--enable-casts",
            "--experimental-ability-pair",
            "--allow-background",
            "--enable-activity",
            "--enable-movement",
        ]);
    }
}
impl Client {
    pub fn connect(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, ConnectionMode::Standard, cancelled)
    }
    pub fn connect_targeting(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, ConnectionMode::Targeting, cancelled)
    }
    pub(crate) fn connect_experimental(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, ConnectionMode::Experimental, cancelled)
    }
    pub(crate) fn connect_activity(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, ConnectionMode::Activity, cancelled)
    }
    pub(crate) fn connect_camp(
        binding: &combat::Binding,
        cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        Self::connect_mode(binding, ConnectionMode::Camp, cancelled)
    }
    fn connect_mode(
        binding: &combat::Binding,
        mode: ConnectionMode,
        mut cancelled: impl FnMut() -> bool,
    ) -> Result<Self, String> {
        let (host, dll) = helper_paths()?;
        let (mut command, xid) = command(binding, &host, &dll, mode)?;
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
                    != if crate::native_game::PAIR_LIFETIME_PROVEN
                        || mode != ConnectionMode::Standard
                    {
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
                    mode,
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
        } else if self.permissions_revoked {
            return Err("Native helper stopped; reconnect required".into());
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
    pub(crate) fn recovery_identity(&self) -> (wire::HostIdentity, bool) {
        (self.host, self.mode.restricted())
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
        scope: wire::RecoveryScope,
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        if !self.mode.experimental() {
            return Ok(NativeActionResult::Guarded(
                "Native recovery is not enabled".into(),
            ));
        }
        if let Some(why) = cancelled() {
            return Ok(NativeActionResult::Guarded(format!(
                "Native recovery cancelled: {why}"
            )));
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
                scope,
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
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        let (outcome, reason) = self.await_outcome(sequence, expected, expires, &mut cancelled)?;
        action_reply(outcome, expected, reason)
    }
    fn await_outcome(
        &mut self,
        sequence: u64,
        expected: wire::Outcome,
        expires: Instant,
        cancelled: &mut impl FnMut() -> Option<&'static str>,
    ) -> Result<(wire::Outcome, String), String> {
        let acknowledgement_deadline = Instant::now() + Duration::from_secs(3);
        let mut stop_sequence = None;
        loop {
            if stop_sequence.is_none() {
                let expired = Instant::now() >= expires;
                let cancel_reason = if expired { None } else { cancelled() };
                if expired || cancel_reason.is_some() {
                    stop_sequence = Some(self.send(wire::Command::Stop)?);
                    if !cfg!(test) {
                        let cause = if expired {
                            "deadline reached".to_string()
                        } else {
                            format!("cancelled: {}", cancel_reason.unwrap_or("unknown"))
                        };
                        crate::combat_log::record(
                            "bridge",
                            format!(
                                "Stop sent for {expected:?} request {sequence} ({cause}), draining acknowledgement"
                            ),
                        );
                    }
                }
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
                    return Ok((reply.outcome, reply.reason));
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
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        if !self.mode.experimental() {
            return Ok(NativeActionResult::Guarded(
                "Native activity is not enabled".into(),
            ));
        }
        if let Some(why) = cancelled() {
            return Ok(NativeActionResult::Guarded(format!(
                "Native activity cancelled: {why}"
            )));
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

    pub(crate) fn move_step(
        &mut self,
        binding: &combat::Binding,
        target: [f32; 3],
        arrival_radius: f32,
        heading_bias: i16,
        source_expires_at: Instant,
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<MoveActionResult, String> {
        if !self.mode.movement() {
            return Ok(MoveActionResult::Guarded(
                "Native movement is not enabled".into(),
            ));
        }
        if let Some(why) = cancelled() {
            return Ok(MoveActionResult::Guarded(format!(
                "Native movement cancelled: {why}"
            )));
        }
        let now = Instant::now();
        let expires_at = source_expires_at.min(now + Duration::from_millis(350));
        if expires_at <= now {
            return Ok(MoveActionResult::Guarded(
                "Native movement observation expired".into(),
            ));
        }
        let Some(deadline_tick) = self
            .clock
            .0
            .checked_add(expires_at.duration_since(self.clock.1).as_millis() as u64)
            .and_then(|t| t.checked_sub(2))
        else {
            return Ok(MoveActionResult::Guarded(
                "Native movement deadline overflow".into(),
            ));
        };
        let sequence = self.send(wire::Command::MoveStep {
            step: wire::MoveStep {
                context: Self::context(binding),
                target,
                arrival_radius,
                heading_bias,
                deadline_tick,
            },
        })?;
        let (outcome, reason) = self.await_outcome(
            sequence,
            wire::Outcome::MoveRecorded,
            expires_at,
            &mut cancelled,
        )?;
        match outcome {
            wire::Outcome::MoveRecorded => Ok(MoveActionResult::Moved),
            wire::Outcome::FlightModeActive => Ok(MoveActionResult::FlightModeActive(reason)),
            wire::Outcome::Guarded => Ok(MoveActionResult::Guarded(reason)),
            _ => Err(format!(
                "Native movement blocked: {reason}; invocation outcome not proven"
            )),
        }
    }

    pub(crate) fn exit_flight(
        &mut self,
        binding: &combat::Binding,
        source_expires_at: Instant,
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        if !self.mode.movement() {
            return Ok(NativeActionResult::Guarded(
                "Native movement is not enabled".into(),
            ));
        }
        if let Some(why) = cancelled() {
            return Ok(NativeActionResult::Guarded(format!(
                "Native exit-flight cancelled: {why}"
            )));
        }
        let now = Instant::now();
        let expires_at = source_expires_at.min(now + Duration::from_millis(350));
        if expires_at <= now {
            return Ok(NativeActionResult::Guarded(
                "Native exit-flight observation expired".into(),
            ));
        }
        let Some(deadline_tick) = self
            .clock
            .0
            .checked_add(expires_at.duration_since(self.clock.1).as_millis() as u64)
            .and_then(|t| t.checked_sub(2))
        else {
            return Ok(NativeActionResult::Guarded(
                "Native exit-flight deadline overflow".into(),
            ));
        };
        let sequence = self.send(wire::Command::ExitFlight {
            activity: wire::Activity {
                context: Self::context(binding),
                deadline_tick,
            },
        })?;
        self.await_action(
            sequence,
            wire::Outcome::FlightExited,
            expires_at,
            &mut cancelled,
        )
    }

    pub fn cast(
        &mut self,
        config: &combat::Config,
        intent: &combat::Intent,
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        if !crate::native_game::PAIR_LIFETIME_PROVEN && !self.mode.experimental() {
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
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        if !config.auto_target {
            return Ok(NativeActionResult::Guarded(
                "Automatic target selection is disabled".into(),
            ));
        }
        self.request_action(config, intent, true, false, &mut cancelled)
    }
    fn request_action(
        &mut self,
        config: &combat::Config,
        intent: &combat::Intent,
        selecting: bool,
        checking: bool,
        mut cancelled: impl FnMut() -> Option<&'static str>,
    ) -> Result<NativeActionResult, String> {
        if self.mode.restricted() {
            return Ok(NativeActionResult::Guarded(
                "Restricted native session rejects combat actions".into(),
            ));
        }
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
            if Instant::now() >= intent.expires_at {
                return Err("Native intent expired".into());
            }
            if let Some(why) = cancelled() {
                return Err(format!("Native request cancelled: {why}"));
            }
            if Instant::now() >= intent.expires_at {
                return Err("Native intent expired".into());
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
    #[test]
    fn activity_only_never_grants_combat_even_with_lifetime_proof() {
        for lifetime in [false, true] {
            let mut command = super::Command::new("unused");
            super::configure_permissions(&mut command, super::ConnectionMode::Activity, lifetime);
            let args: Vec<_> = command.get_args().collect();
            assert_eq!(
                args,
                [
                    "--experimental-ability-pair",
                    "--allow-background",
                    "--enable-activity"
                ]
            );
        }
    }

    #[test]
    fn camp_permissions_exclude_casts_and_targeting_with_or_without_lifetime_proof() {
        use super::*;
        for lifetime in [false, true] {
            let mut command = Command::new("unused");
            configure_permissions(&mut command, ConnectionMode::Camp, lifetime);
            assert_eq!(
                command.get_args().collect::<Vec<_>>(),
                [
                    "--experimental-ability-pair",
                    "--allow-background",
                    "--enable-activity",
                    "--camp-only",
                    "--enable-movement"
                ]
            );
        }
        assert!(ConnectionMode::Camp.restricted());
        assert!(ConnectionMode::Camp.movement());
        assert!(!ConnectionMode::Activity.movement());
        assert!(!ConnectionMode::Experimental.restricted());
    }
    #[test]
    fn experimental_combat_retains_its_original_permissions() {
        use super::*;
        let mut command = Command::new("unused");
        configure_permissions(&mut command, ConnectionMode::Experimental, false);
        assert_eq!(
            command.get_args().collect::<Vec<_>>(),
            [
                "--enable-targeting",
                "--enable-casts",
                "--experimental-ability-pair",
                "--allow-background",
                "--enable-activity",
                "--enable-movement"
            ]
        );
    }
    #[cfg(unix)]
    #[test]
    fn late_action_ack_is_drained_after_stop_without_replaying() {
        for guarded in [false, true] {
            late_activity_reply(guarded);
        }
    }
    #[cfg(unix)]
    fn late_activity_reply(guarded: bool) {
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
    emit(seq,sys.argv[2])
for line in sys.stdin:
    r=json.loads(line); op=r['command']['op']
    if op=='activity': threading.Thread(target=delayed,args=(r['sequence'],)).start()
    elif op=='stop': emit(r['sequence'],'stopped')
    elif op=='shutdown': break
"#;
        let mut child = Command::new("python3")
            .args([
                "-u",
                "-c",
                script,
                &wire::VERSION.to_string(),
                if guarded {
                    "guarded"
                } else {
                    "activity_recorded"
                },
            ])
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
            mode: ConnectionMode::Experimental,
            permissions_revoked: false,
        };
        let action = wire::Command::Activity {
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
        };
        let sequence = client.send(action.clone()).unwrap();
        assert_eq!(
            client
                .await_action(
                    sequence,
                    wire::Outcome::ActivityRecorded,
                    Instant::now() + Duration::from_millis(30),
                    || None
                )
                .unwrap(),
            if guarded {
                NativeActionResult::Guarded("owned fixture".into())
            } else {
                NativeActionResult::Completed
            }
        );
        assert!(client.send(action).is_err());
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
    fn helper_paths_support_fhs_and_flat_native_layouts_with_strict_env_override() {
        let base = std::env::temp_dir().join(format!(
            "dcuo-helper-layout-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let dll_name = format!("dcuo_native_bridge_v{}.dll", wire::VERSION);
        let fhs_exe = base.join("fhs/bin/dcuo-companion");
        let fhs_native = base.join("fhs/libexec/dcuo-companion/native");
        std::fs::create_dir_all(&fhs_native).unwrap();
        std::fs::write(fhs_native.join("dcuo-native-host.exe"), b"host").unwrap();
        std::fs::write(fhs_native.join(&dll_name), b"dll").unwrap();
        let (host, dll) =
            resolve_helper_pair(&candidate_helper_dirs(None, Some(&fhs_exe)), wire::VERSION)
                .unwrap();
        assert_eq!(
            host,
            fhs_native
                .join("dcuo-native-host.exe")
                .canonicalize()
                .unwrap()
        );
        assert_eq!(dll, fhs_native.join(&dll_name).canonicalize().unwrap());

        let flat_exe = base.join("flat/dcuo-companion.exe");
        let flat_native = base.join("flat/native");
        std::fs::create_dir_all(&flat_native).unwrap();
        std::fs::write(flat_native.join("dcuo-native-host.exe"), b"host").unwrap();
        std::fs::write(flat_native.join(&dll_name), b"dll").unwrap();
        let (host, dll) =
            resolve_helper_pair(&candidate_helper_dirs(None, Some(&flat_exe)), wire::VERSION)
                .unwrap();
        assert_eq!(
            host,
            flat_native
                .join("dcuo-native-host.exe")
                .canonicalize()
                .unwrap()
        );
        assert_eq!(dll, flat_native.join(&dll_name).canonicalize().unwrap());

        let missing_override = base.join("missing");
        assert_eq!(
            candidate_helper_dirs(Some(missing_override.clone()), Some(&flat_exe)),
            vec![missing_override.clone()]
        );
        assert!(
            resolve_helper_pair(
                &candidate_helper_dirs(Some(missing_override), Some(&flat_exe)),
                wire::VERSION
            )
            .is_err()
        );
        let empty_override = base.join("empty");
        std::fs::create_dir_all(&empty_override).unwrap();
        assert_eq!(
            resolve_helper_pair(
                &candidate_helper_dirs(Some(empty_override), Some(&flat_exe)),
                wire::VERSION
            )
            .unwrap_err(),
            "Native ability helpers are not installed"
        );
        let _ = std::fs::remove_dir_all(&base);
    }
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
}
