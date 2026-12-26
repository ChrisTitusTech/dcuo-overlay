# Steam Deck / SteamOS guide

DCUO Companion works on Steam Deck running **SteamOS** in **Desktop Mode**
(handheld or docked with a second monitor).

## Recommended package: portable tarball

SteamOS uses an immutable (read-only) root filesystem, so RPM packages are not
recommended. Use `DCUO-Companion-0.4.0-linux-x86_64.tar.gz` instead:

```sh
tar -xzf DCUO-Companion-0.4.0-linux-x86_64.tar.gz
cd DCUO-Companion-0.4.0-linux-x86_64
./install.sh
```

This installs everything into `~/.local` with **no `sudo`** and without
modifying SteamOS system files:

- `~/.local/bin/dcuo-companion`
- `~/.local/libexec/dcuo-companion/native/dcuo-native-host.exe`
- `~/.local/libexec/dcuo-companion/native/dcuo_native_bridge_v10.dll`
- `~/.local/share/applications/dcuo-companion.desktop`
- `~/.local/share/icons/hicolor/scalable/apps/dcuo-companion.svg`
- `~/.local/share/doc/dcuo-companion/`

To run it directly without installing:

```sh
./bin/dcuo-companion
```

To uninstall (settings and imported maps in `~/.config` and `~/.local/share`
are preserved):

```sh
./install.sh --uninstall
```

## Using the AppImage on SteamOS

If you prefer the single-file AppImage (`DCUO-Companion-0.4.0-x86_64.AppImage`),
it also bundles the ABI 10 native bridge helpers. If SteamOS does not have
`libfuse2` available, run it with extract-and-run mode:

```sh
chmod +x DCUO-Companion-0.4.0-x86_64.AppImage
APPIMAGE_EXTRACT_AND_RUN=1 ./DCUO-Companion-0.4.0-x86_64.AppImage
```

## Desktop Mode vs Game Mode

- **Desktop Mode** is recommended. Both DCUO (via Proton/XWayland) and DCUO
  Companion share the desktop X11/XWayland display, allowing normal window
  management, process discovery, and native bridge binding.
- **Game Mode** uses nested Gamescope displays. The companion is not validated
  inside Game Mode because the game window and companion may not share the same
  `_NET_CLIENT_LIST` X11 root window.
- On the Deck's `1280x800` screen, the companion opens at `640x720` (minimum
  `320x260`) and scales down comfortably. A mouse/keyboard (or dock with a
  second monitor) is recommended when configuring rules or Patrol routes.

## Memory read access (`ptrace_scope`)

DCUO Companion reads game memory through `process_vm_readv` and never modifies
system security policy or requests root permissions automatically. If you see
a `Permission denied` (`EPERM`) error when connecting:

1. Check the active setting in Konsole:
   ```sh
   cat /proc/sys/kernel/yama/ptrace_scope
   ```
2. If it is `1` and you want to allow same-user reads for the current boot
   only (resets on reboot):
   ```sh
   sudo sysctl kernel.yama.ptrace_scope=0
   ```
   You can set it back to `1` at any time with:
   ```sh
   sudo sysctl kernel.yama.ptrace_scope=1
   ```

## Steam library on a microSD card

When connected to a running game session, DCUO Companion detects the `COOKEDPC`
map directory directly from the running `DCGAME.EXE` path, including installs on
a microSD card. If you want to browse or import maps while the game is closed,
set the `COOKEDPC` path manually in **Settings**.

## Bundled features and known limits

- **Native bridge helpers (ABI 10)**: bundled in all 0.4.0 release packages for
  Auto Combat, Camp, Patrol, flight-mode exit, and anti-away. Requires Proton's
  `wine64`/`wine` and the matching exact game build.
- **Per-process Mute**: uses `pactl` (PipeWire/PulseAudio). Works when `pactl`
  is available in your SteamOS session.
- **Broker OCR hotkey**: currently supports only the `2560x1440` English game
  layout with `tesseract` installed, so it does not apply to the handheld
  `1280x800` screen.
- **Live hardware status**: SteamOS packaging, user-local install/uninstall, and
  AppImage/tarball X11 startup are validated offline. Physical Steam Deck live
  game validation remains a manual user test.
