# DCUO Companion 0.4.0

## Highlights

- **Steam Deck / SteamOS support & portable bundle**:
  - Added a self-contained portable Linux tarball
    (`DCUO-Companion-0.4.0-linux-x86_64.tar.gz`) with a sudo-free `install.sh`
    user-local installer (`~/.local`) that works on SteamOS's read-only root
    filesystem without requiring `libfuse2`.
  - Added a [Steam Deck / SteamOS guide](steamos.md) covering Desktop Mode,
    AppImage extract-and-run mode, `ptrace_scope`, microSD `COOKEDPC` paths, and
    known limits.
- **Bundled ABI 10 native bridge helpers**:
  - Release packages (Linux tarball, AppImage, RPM, and Windows installer) now
    bundle `dcuo-native-host.exe` and `dcuo_native_bridge_v10.dll` so Auto
    Combat, Camp, Patrol, flight-mode exit, and anti-away work out of the box.
  - Added flat `<exe_dir>/native` helper discovery alongside
    `<prefix>/libexec/dcuo-companion/native` while keeping
    `DCUO_NATIVE_BRIDGE_DIR` as a strict override.
- **Flight-mode detection & ABI 10 exit**:
  - Detects active flight mode in `native_move` and uses ABI 10 to exit flight
    cleanly with capped exit-flight toggles.
  - Pauses Patrol outside the route's elevation envelope and adds a stationary
    watchdog instead of holding permanently.
- **Extended-run combat, patrol, and input reliability**:
  - Enforced strict authorization epoch checks before `move_step` submission,
    kept `move_step` resilient to transient `None` captures, and checked expiry
    before cancellation in the native bridge.
  - Fixed extended-run patrol stalls, idle holds, and stale-intent restarts;
    preserved unrelated replan intents and refreshed hold guards only on
    confirmation.
  - Skipped Win keys in background mode, cooled down heading adjustments,
    extended idle grace, scoped conflict tracking per action, debounced vertical
    drift, and paused cleanly on mode switches.
  - Improved combat guard, deadline, wait (`0x4000000`), target, and patrol
    stuck diagnostics.
- **Audio & security fixes**:
  - Fixed PipeWire per-process mute lookup and queued unmute races.
  - Updated `rustls` to `0.23.49` and resolved crates flagged by `cargo-audit`
    (zero advisories).

## Validation limits

- Physical Steam Deck live-game validation and long-session/native Windows
  acceptance remain open. See [SteamOS guide](steamos.md).
