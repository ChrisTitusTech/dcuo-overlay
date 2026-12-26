# DCUO Companion

A native Linux and Windows companion application written in Rust for DC Universe
Online (Wine/Proton on Linux, native on Windows). It displays game information in a normal
managed window on another monitor, reads game memory, and cross-checks supported
character fields through [dcuobot-api](https://github.com/DCUOBot/dcuobot-api).
Its Map tab previews experimental live position on locally imported open-world
and indoor maps.

**Status: experimental live map preview.** The managed application displays API
character references, experimental memory resources/position, and automatic maps
from the local game installation. All 313 installed main overviews pass import
and cache validation; this is not live calibration of every instance. The user confirmed matching map/marker movement in Gotham and the
MHDT0107 indoor area. Current-character identity, quantitative indoor accuracy, multi-launch
profiles and full release acceptance remain incomplete. See
[live map evidence](docs/live-map-preview.md).

The local experimental Combat tab adds nearby NPC observations and a guarded
slot 2 Birds' Blitz / slot 3 Gravity Well cooldown profile. Open **Combat** in the
normal app, choose abilities and auto-targeting, then turn on **Automatic combat
(this session)** and return to the game. Auto Combat starts off. Combat runs without a
cast-count or duration limit, including while another app has focus. Temporary
gameplay guards pause inputs while keeping the
toggle on, then resume after a cooldown and fresh checks. Unconfirmed native
results remain held for an explicit reset; Off and Stop cancel recovery. See
[combat test controls, evidence and limits](docs/combat.md).

**Anti-away starts automatically**, even with Auto Combat off. On a supported
game session it requests a small camera movement every 30 seconds while
gameplay is eligible, including in the background. Pause, disconnect, chat,
menus and unsafe or unknown gameplay inhibit activity.

**Camp** is a separate toggle below Auto Combat. Turn it on to save your current
spot. If you move more than 100 game units away, the companion steers back
until you are within 35 units. Auto Combat can stay off. Turning Camp off
clears the spot. **Stop game inputs** or **Ctrl+Shift+F9** stops Camp, combat
and anti-away together.

The Broker tab compares your observed listings with other sellers' asking prices.
Keep the companion's Broker tab selected, open My Wares in game, then browse or
search for competing items. Observations remain visible for 15 minutes, with ages
and partial coverage shown. Prices come from the read-only client cache; no public
Broker API was found. Stack sizes and item variants still need in-game confirmation.
See [Broker usage and limitations](docs/broker.md).

On Character, select **Solo**, **Duo**, **Group** (four-player alerts and
operations), or **Raid** (eight-player content) under On Duty Feats. Solo is
selected at launch. Switching categories keeps search, faction and Show done
settings. Shared feats appear under each applicable mission and count once in
the selected category's summary. Look up an exact
character name/world to load API completion data, then use Refresh feats when
needed. With the supported game connected, the tab automatically uses live
completion for the current in-game character and refreshes about every eight
seconds while visible. It reads the client's feat definitions without needing the
in-game Feats menu open. Definitions and confirmed completions are cached for the
connected character session, including across tab switches. Completed feats never
revert to incomplete; refreshes check unfinished progress and new completions.
Restarting or reconnecting rebuilds this memory cache. API character details remain
a separate reference. The checklist retains previously read rows during scan gaps
and merges new findings. The cached API character faction filters both API and
memory views consistently; it does not verify live identity. The All/Hero/Villain
filter is saved across launches and can be changed on Character. A new character
lookup selects that reference faction; connecting a process preserves the reference.
Missions with the most remaining feat points appear first. Totals count only
confirmed incomplete feats with known rewards for the selected faction. Search
and Show done do not change totals. Completed feats are hidden unless Show done is
checked. Search matches mission names, feat names and requirements. Character
details and experimental Log remain available.

**Catalog coverage is partial.** Solo includes 40 missions and 171 entries with
24 mapped IDs. The [public feat catalog](https://toondata-census.brandonjoea3.workers.dev/feat-catalog)
supplies 199 distinct IDs across 14 Duo, 30 Group and 18 Raid mission entries.
Entry requirements and faction restrictions are unknown where unverified.
Live client definitions can resolve additional
entries by an exact trimmed title and reward. Duplicate titles require a unique
exact mission-requirement match. Unsupported or ambiguous matches remain unknown. Account-only unlocks do not count
as completed by the current character. Unknown completion remains visible. Nekron's Lair
and Summit of Sorrow currently lack documented feat lists. Census retrieval time
does not establish in-game freshness, and the selected API character is not
automatically verified against the controlled player. Sources and coverage are
available under each mission's Details. No personal snapshots are bundled.

## Install version 0.1

Download the AppImage, RPM or Windows EXE installer from
[GitHub Releases](https://github.com/ChrisTitusTech/dcuo-overlay/releases).
See [installation, requirements and known limits](docs/release-0.1.md).
The project is licensed under [GPL-3.0-only](LICENSE).

## Run the application

Use Linux/X11 or Windows x86_64 and Rust 1.95 or newer:

```sh
cargo run --locked --bin dcuo-companion
cargo run --locked --no-default-features --bin dcuo-probe -- self-test
cargo run --locked --no-default-features --bin dcuo-probe -- list
```

In the window, refresh/select the game process and Connect to inspect its build
and read access. Enter an exact character name/world and choose Look up reference
for API data. Scan next bounded step searches the selected process for matching
name bytes, separately labeled as unverified string evidence. Diagnostics shows
the actual process/build, application version and backend. Pause, Disconnect,
Settings, About and Quit are available. Current area automatically imports the matching installed map in the background,
even while another tab is open, and switches when fresh area evidence changes.
The game installation is detected on connection; Settings allows a CookedPC
path override and disabling automatic imports. Browse preserves manual selection.
Missing maps or ambiguous area evidence hide the marker; Retry current map
retries a failed import. Multi-floor selection is not yet proven. See
[local import details](docs/local-map-import.md).
DWM owns placement, tags, borders, and focus; use its controls to choose a monitor.

Optional reconnect recovers only one fresh session with the same executable build;
manual Disconnect cancels recovery. API references retain their original receipt
time through a five-minute local cache and honor service cooldowns. Closing the
application cancels incomplete map imports. Preferences can be reset without
deleting imported maps. See [local install and rollback](docs/local-install.md)
and [offline validation and remaining live checks](docs/offline-hardening.md).

See [development instructions](CONTRIBUTING.md) for explicit-PID inspection,
bounded name-search experiments, X11 checks, and build requirements.

## First milestone

A complete application with Character, Map, and Diagnostics tabs, shared session
controls/status, Settings, Help/About, and desktop integration. The Character tab
shows the active character, proven memory fields, and per-field API verification.
The Map tab adds a live position marker, area/floor display, zoom/pan, and
follow/recenter. First-release coverage includes both open-world and indoor/
instance maps, with supported areas listed explicitly. Unknown maps, stale
positions, and unproven fields remain visibly unavailable.

The initial target is DWM-Titus on X11. The main window must be managed
(`override_redirect=false`), with DWM handling placement, tags, borders, and focus.
Phase 0 must verify operation on a separate monitor while the game is active,
including fullscreen gameplay, focus switching, and display reconnection.

First-release packaging precedes optional personal combat analytics, encounter
history, timers, and other quality-of-life features. These depend on establishing
reliable sources.

## Project documents

- [Specification](SPEC.md): scope, architecture, data contracts, and constraints.
- [Roadmap](ROADMAP.md): implementation phases and acceptance criteria.
- [Tasks](TASKS.md): current status and actionable checklist.
- [Contributing](CONTRIBUTING.md): development and validation expectations.
- [Agent conventions](AGENTS.md): durable repository instructions.

## Data sources

Game memory provides live observations. The API provides character and reference
data that can corroborate selected fields. API matches do not certify an entire
memory layout. Current health, cooldowns, combat events, and live position/zone/
floor are not exposed by the inspected API contract. Live maps need independently
proven memory observations and correctly matched, calibrated map assets.

Optional combat-log support will be evaluated for event-based analytics. Each
feature must identify its source and distinguish measurements from estimates.

## References

- [DCUO-Assistant](https://github.com/265ada/DCUO-Assistant): feature inspiration.
- [dcuobot-api](https://github.com/DCUOBot/dcuobot-api): character and reference API.
- [Linux process memory reads](https://man7.org/linux/man-pages/man2/process_vm_readv.2.html).
- [egui](https://docs.rs/egui/latest/egui/): initial Rust UI candidate.

No reference-project code is included. Dependency and source licenses must be
checked before incorporating external code or assets.

On the Map tab, enable **Ground spawns** to show recognized spawn objects exposed
by the running client. The switch is saved and defaults to off. Discovery runs
in bounded background steps; the status shows progress. Colored diamonds identify
recognized spawn visuals, while the yellow circle remains your character.
Unloaded spawns and collected/uncollected status are unavailable.

Orange diamonds mark recognized exobyte spawns whenever the Ground spawns layer
is enabled and the client exposes a valid live object.

Spawn locations stay cached during partial scans and temporary read gaps. A
location disappears after two consecutive complete scans miss it; seeing it again
resets that count. These are last-seen locations, not a guarantee that a spawn is
available. The cache clears on a confirmed area/character/session change and is
not saved to disk. Turning the layer off hides cached locations without erasing
them in the same context.

Broker hotkey: selecting an item in the game's **Tradable Inventory** automatically
loads its name into our Broker tab. **Ctrl+Shift+P** pastes that name into the focused
search field. Run the search normally; fresh results prepare the lowest observed
single-item price minus $1. Back on the same item, the next hotkey fills **Sell Price**
without submitting. No arm button. Requires the supported 2560x1440 English layout
and Tesseract; see [Broker workflow](docs/broker.md) for setup and limits.

Starting with 0.1.1, wiki tokens are saved automatically and restored
on restart. Windows protects them with user-bound DPAPI encryption; Linux uses
a separate user-owned 0600 file in a private configuration directory. **Clear
token** removes the saved copy. Storage failures are shown in the Wiki tab.
Version 0.1.0 required pasting the token after each restart.

With a wiki token, version 0.1.1 automatically checks loaded Census item IDs
and contributes unknown item definitions and available icons, even while another
tab is open. Batches contain at most 50 IDs and run at least 90 seconds apart.
The Wiki tab shows progress and offers **Pause automatic missing-item uploads**.
The running character must match the linked wiki character. Existing wiki IDs
are skipped. This covers supported item data, not every Census record type.
Automatic uploads require the matching wiki server update; older servers block
automatic uploads. See [0.1.1 release notes](docs/release-0.1.1.md).

Version 0.1.2 fixes external links, including **Open wiki token settings**, on
Linux and Windows. See [0.1.2 release notes](docs/release-0.1.2.md).

Version 0.2.0 introduces the compact HUD Split Deck interface, native combat
targeting safety limits (range cap and vertical delta filter), Monsters-only
NPC roster filtering, persistent combat trace logging, and layout/performance
improvements. See [0.2.0 release notes](docs/release-0.2.0.md).

Version 0.3.0 adds two-point **Patrol** mode with persistent saved routes and
monster-engage holding, independent **Camp** and anti-away helpers, the
`KeyBind` modifier-mask fix, On Duty feat category filters, and major procfs
polling performance improvements. See [0.3.0 release notes](docs/release-0.3.0.md).

Version 0.4.0 adds a portable SteamOS/Steam Deck tarball with user-local
`install.sh`, bundles the ABI 10 native bridge helpers in all release packages,
adds flight-mode exit and extended-run patrol/combat reliability fixes, fixes
PipeWire per-process mute lookup, and updates security dependencies. See
[0.4.0 release notes](docs/release-0.4.0.md) and the
[Steam Deck / SteamOS guide](docs/steamos.md).

On **Steam Deck / SteamOS**, use `DCUO-Companion-0.4.0-linux-x86_64.tar.gz`
rather than the AppImage. Its `./install.sh` script installs the binary and
bundled ABI 10 native helpers into `~/.local` with no `sudo`, survives SteamOS
updates on the read-only root filesystem, avoids `libfuse2` issues, and keeps
the helper paths out of temporary `/tmp` mounts. Use the AppImage only if you
specifically want a single portable file (run with `APPIMAGE_EXTRACT_AND_RUN=1`
if `libfuse2` is unavailable).
