# Specification

Status: the managed application displays API references and build-gated
experimental live resources/position. On-demand local imports cover all 313 installed
main map overviews, with automatic area switching and private cache reuse. Gotham has a paired landmark observation;
the user confirmed matching map/marker movement in Gotham and MHDT0107. Offline hardening includes exact-build reconnect,
bounded API caching/retry, cancellable import and per-entry calibration metadata. Profile,
identity, quantitative indoor accuracy, floor handling and full phase acceptance
remain incomplete. See
[live map evidence](docs/live-map-preview.md).
Requirements below remain acceptance targets; no phase is fully complete.

December 10 work now includes experimental NPC observations, native relationships,
ability cooldown/resource observations and a guarded combat executor. The local
test profile targets key 2 Birds' Blitz and key 3 Gravity Well. Full combat and
cross-platform live acceptance remain open; released packages are unchanged.

Earlier local tests exposed reader/arming failures. The bounded native follow-up
now confirms both slot cooldowns, repeated slot 2 cycles and automatic hostile
target acquisition; general combat acceptance remains open. The user requested
ability activation without broadcasting desktop keys. Key-based live testing is
stopped. Native activation has an installed guarded prototype and a session-only
experimental executor; see the
[identified native path and remaining contracts](docs/combat-native-activation.md).

## Objective

Build a native Linux Rust companion application that displays useful DCUO
information in a managed window on a separate monitor from the game running under
Wine/Proton. Read live game state externally and use dcuobot-api to corroborate
fields that have equivalent API representations.

Extend the companion with a Combat surface that reads nearby monsters, evaluates
their range and current combat conditions, and can send configured attack,
block, dodge and ability actions through separately guarded execution. The current
slot 2/3 test uses original native game events without desktop key broadcasts.
Keep game observation read-only and execution separately testable and explicitly enabled.

## Initial scope

- Discover and select the Linux process hosting the intended DCUO session.
- Identify its executable build and supported memory profile.
- Read character identity and incrementally proven live fields.
- Cross-check identity and comparable profile fields against the API.
- Display an interactive, resizable DWM-managed X11 window on another monitor.
- Provide a complete application shell with Character, Map, and Diagnostics tabs,
  connection controls, settings, help, and desktop integration.
- Display the current character's position on a 2D Map tab, covering open-world
  and indoor/instance maps in the first release. Automatically load installed
  main overviews as the area changes; retain explicit per-map calibration and
  floor-support status rather than claiming universal live alignment.
- Handle loading, character switching, game exit, restart, and API outages.

Memory access remains read-only. The December 10 combat design supersedes the
earlier blanket exclusion of gameplay automation only for the combat inputs
defined below. The user subsequently authorized the in-process hook bridge;
existing readers remain read-only and the bridge calls original game events,
without raw game-memory patches. The existing
Broker search investigation retains its separate constraints. Purchases, sales,
cancellations, unrelated automation and automatic system security changes remain
outside scope. The user's follow-up authorizes implementing the workflow and
local deployment for testing, including the specified 2/3 ability profile.
Publication remains separate.

The later session explicitly requests automatic hostile-NPC selection when no
target is selected. Select only a fresh living, targetable, proven hostile NPC in
the same world and configured ability range; preserve an existing target. Invoke
the original target-selection event, then require a fresh matching target before
planning a cast. Merely choosing a candidate never authorizes an ability.

The subsequent target-confirmation fix distinguishes unknown target observations
from a proven empty slot. A validated completed target-selection acknowledgement
may be reconciled automatically: accept a newer coherent observation of the
expected target, preserve a changed target and cool down, or replan after a
capture begun beyond the original two-second confirmation deadline proves empty.
Missing/stale target data waits without another action; known context changes
pause and require fresh rearming. A target watch alone cannot latch a permanent
hold. Transport uncertainty and ability delivery/release/cooldown failures require
the separate read-only executor reconciliation below. Off/Stop cancel automatic
rearming, and every later selection/cast still
needs a new valid intent and native execution-time checks.

Relationship checks prioritize living NPCs rather than letting nearby corpses
consume the query budget. Check at most 16 candidates per capture, reserving
the living selected NPC and nearest living in-range NPC, then rotating through
remaining in-range candidates by stable session-local entity keys. Spare slots
may cover farther NPCs within the roster radius. Scope cursor state to the current owner/pawn/world;
movement and list ordering must not starve candidates. Store no relationship
permissions between captures. Missing/unqueried fields remain unknown and the
existing 200 ms capture, read/byte and execution-time validation bounds remain.

The user approved experimental native slot 2/3 casts despite the remaining
release-lifetime gap, removed the eight-attempt limit, then requested that the
session toggle stay on through temporary guards. Keep requested-on intent
separate from actual execution permission. Known pre-dispatch interruptions
(menus/chat, death, missing/stale observations or connection/session
changes) pause inputs and enter a cooldown instead of turning the toggle off.
Retry no sooner than one second, with a newer capture/sequence and full fresh
exact-build, ownership, gameplay, target and readiness proofs before dispatch.
There is no cast-count or duration limit while enabled. The later explicit
background request removes desktop foreground focus as a prerequisite for this
native slot 2/3 experiment. Continue while another application has focus, with
exact process creation/build, selected game window/thread, owner, chat/menu,
target, readiness, release and cooldown checks unchanged. ABI4 requires explicit
background permission on the experimental native host; observation/normal modes
and Broker/desktop input do not inherit it. Never move focus or send desktop
ability keys as a substitute.

Keep one pending action and require release plus an exact-slot positive cooldown
confirmation before another action. Unknown delivery/release or interrupted /
expired postconditions inhibit new inputs until executor retirement and the
read-only quiescence/readiness proof below pass. Fresh configuration alone never
clears uncertainty. A structured native
acknowledgement that proves no original event was invoked is a recoverable guard;
never infer that certainty from an error's human-readable text. ABI3 separates
those preflight acknowledgements from replay, panic, partial and unknown results.
Off, Stop and emergency Stop cancel all future retries and revoke armed intent.
Production acceptance remains closed. Session permission is never saved, and
ordinary startup never arms automatically. Do not infer general combat or
long-session acceptance.

The normal companion exposes **Automatic combat (this session)**, ability
toggles, auto-target selection and Stop. Each arm attempt has an original deadline
of at most 30 seconds; an expired pre-dispatch arm attempt is a cooldown, not a
renewed stale request. Configuration edits invalidate execution and cool down
while retaining requested-on intent; resetting preferences turns it off.

The December 12 follow-up requests activity at normal startup and with Auto
Combat off. Only a fresh supported gameplay session can authorize it. Once
armed, send one small original MouseX axis event every 30 seconds, including
when no hostile target is available. The event can slightly adjust the camera;
it does not move the character's position or send desktop keys. Validate the
exact supported binding and complete native route, use the real local controller
and preserve the native input-source mode. Activity shares the single executor
and must wait for any pending target/cast confirmation. Its original deadline
cannot outlive the authorizing capture. Require both a consumed-event return and
an immediate idle-counter reset; uncertain outcomes require read-only executor
reconciliation. Combat Off cancels combat and requires fresh authorization
without casting or target selection. Camp alone can also authorize movement.
Stop and emergency Stop revoke all three features. Chat, menus, death, stale
captures and unsupported context inhibit activity. Never patch idle counters or Away flags, reuse previous
authorization or imply indefinite acceptance from a short test.

Camp is a session toggle below Auto Combat. Enabling captures a fresh position
for the selected process, character and world. Keep it across combat toggles,
clear it on Stop, Camp Off or binding change, and never persist the anchor.
Start returning beyond 100 horizontal units and stop within 35.
Use a separate 250 ms retry after five seconds without progress or an initial
Camp-only interruption. Keep at least one second between native recovery proofs.
Pause on outward movement over five units per capture and require a fresh
settled position after 250 ms. Allow repeated steps after over 0.5 units of
measured progress or up to four frames to test a corrected heading. ABI9
carries a signed steering correction based on two agreeing displacements
after acknowledged steps. Keep the original anchor and all native distance
checks. After a second stall, hold until observed progress
or a new anchor. Clear beyond 2500 horizontal units or 400 vertical units. Apply the same input ownership,
freshness, gameplay and cancellation checks with or without Auto Combat.
When both the retired and replacement helpers are restricted to activity or
Camp, recovery checks gameplay and input quiescence without reading the
ability tray, cooldowns or resources. Retain full combat recovery after a
combat-capable helper stops, even when switching to Camp.

Casts, targeting and activity share a rolling limit of eight attempts per five
seconds, at least 250 ms apart. Camp movement waits at least 16 ms after an
acknowledged step or 250 ms after a guard, independently of that limit.
Physical input conflicts defer all actions for two seconds.
Stop, release and pending confirmations bypass the limiter. Record guarded
attempts separately from native acknowledgements and observed outcomes.

## Architecture

Start with one Rust application and separately testable modules. Split into
workspace crates only when boundaries or testing needs justify it.

| Module | Responsibility |
| --- | --- |
| Process discovery | Session selection, process identity, executable mappings, lifecycle |
| Memory reader | Bounded external reads, access errors, partial-read handling |
| Memory profiles | Build fingerprints, signatures, pointer resolution, field decoding |
| API client | Typed character/reference responses, caching, retries, rate limiting |
| Validation | Per-field comparison, freshness, identity binding, provenance |
| State and events | Timestamped observations, lifecycle transitions, replay fixtures |
| Combat observations | Bounded current-world monster discovery and independently valid player, target and combat fields |
| Combat evaluator | Pure range checks, configurable rules, deterministic arbitration and expiring action intents |
| Input coordinator and executor | Exclusive desktop-input ownership, dispatch guards, bounded taps/holds/chords and cancellation |
| Map catalog and projection | Zone/instance/floor matching, map assets, calibrated coordinates, coverage |
| Companion UI | Application shell, tabs, normal input, scaling, unavailable/stale states |
| Local storage | Configuration, selected history, schema versioning |

Initial technology candidates are process_vm_readv for reads and egui for UI.
The initial desktop target is native X11 under DWM-Titus with the game and
companion window on different monitors. Choose the window/rendering integration
after it proves the managed-window contract below. Wayland and other window
managers are deferred compatibility work. Picom may be present in the desktop
session, but the application must not require it for transparency or stacking.

Keep memory polling and network work off the UI thread. Bound queues and buffers.
Measure polling and rendering costs before setting production update intervals.

## DWM-Titus companion-window contract

Create the main companion window as a normal managed X11 top-level window with
`override_redirect = false` and `_NET_WM_WINDOW_TYPE_NORMAL`. Preserve that behavior
when the main window is recreated. DWM controls its borders, tiling/floating,
focus, tags, placement, and resizing. Do not embed it into or modify the Wine
game window.

Use stable identity before mapping: `WM_CLASS` instance `dcuo-companion`, class
`DcuoCompanion`, and `WM_NAME`/`_NET_WM_NAME` title `DCUO Companion`. Keep character
names and changing status inside the panel so DWM rules remain stable. Ordinary
egui/winit window integration is a candidate; verify the actual X11 attributes
and DWM behavior before selecting the backend.

- Monitor placement: keep the main window on a user-selected monitor separate
  from the game. Use normal DWM monitor/tag controls and, for repeatable startup,
  document a narrowly matched per-user rule in
  `${XDG_CONFIG_HOME:-$HOME/.config}/dwm-titus/window-rules.toml`. Select the monitor
  index and tag from the actual desktop layout in Phase 0; do not hard-code a
  second-monitor index or continually override DWM placement. Recheck the mapping
  after display changes. If that monitor is unavailable, keep the window reachable
  on an available monitor and allow normal DWM controls to relocate it.
- Input and focus: accept normal pointer, scroll, and keyboard input. The user
  changes focus through DWM normally; data refreshes and game lifecycle events
  must not activate or raise the companion window. Record startup focus behavior
  and test focus switching while the game is fullscreen.
- Visibility and lifecycle: follow the companion window's own DWM tag visibility.
  Keep displaying updates while the game has focus on the other monitor. Do not
  automatically hide or close the companion when the game loses focus, changes
  tags, minimizes, or exits. Show disconnected, stale, or unavailable states as
  appropriate and recover on game restart without leaking old character data.
- Layout and rendering: use an opaque, readable interface with adjustable UI
  scaling and a layout that handles ordinary DWM tiling and resizing. Save UI
  preferences while leaving window geometry and workspace policy to DWM. Verify
  rendering with and without Picom and recovery after monitor/resolution changes.

On-game drawing, click-through/edit modes, alpha transparency, always-on-top
rules, fullscreen stacking exceptions, and game-relative positioning are outside
the revised scope. The primary acceptance setup is two monitors: game on one,
managed companion on the other. Validate windowed and fullscreen gameplay,
ordinary window management, focus changes, and display reconnection in Phase 0.

## Application shell and current-character workflow

The first usable milestone is a complete companion application with the following
surfaces. All tabs share one selected game session and one observation model;
switching tabs must not start duplicate readers or change the current character.

| Surface | Required behavior |
| --- | --- |
| Persistent header | Current character/world when known, selected game session, connection state, and Refresh sessions / Connect / Disconnect controls |
| Character tab (default) | Character identity, live resource values, proven stats, and per-field source/freshness/comparison states |
| Map tab | Current area and floor, 2D map, live position marker, zoom/pan, follow, recenter, and clear location/support status |
| Combat tab (planned) | Nearby monsters and range, rule configuration, observation/dry-run state, armed status, Stop and decision reasons |
| Diagnostics tab | Build/profile compatibility, read health, last successful sample, API state, map/calibration version, actionable errors, and sanitized diagnostic export |
| Settings | API URL/world fallback, UI scale/theme, bounded polling preferences, reconnect preference, map asset location, and validated reset-to-defaults |
| Help / About / Quit | Setup and troubleshooting guidance, version/license/asset credits, and orderly shutdown |
| Persistent status bar | Separate memory and API status, last update age, loading/paused/stale indication, and a link to details |

Connection and lifecycle requirements:

- Launch into a usable shell even when the game, API, or map assets are absent.
  Automatically discover and connect to exactly one supported session at startup;
  wait and retry discovery while the game is absent. Never attach to an arbitrary
  process when several match. Display enough identity to select one without dumping process memory.
  Selecting a process observes its active character; it does not change the game.
- Show explicit states for no game, session selection, checking build/access,
  connected/waiting for character, reading, loading/character switch, paused,
  access denied, unsupported build, read failure, and disconnected. Pair errors
  with Retry, session selection, or relevant help. API outages have independent
  status and must not disable otherwise valid local observations.
- Support pausing/resuming reads and disconnecting from the UI. Paused values
  must be labeled as such and must not keep a live map marker. On game restart,
  revalidate process identity and profile before reconnecting; do not reuse a PID
  or resolved addresses blindly. Disconnect cancels automatic reconnect until
  the user connects again.
- Clear old character values, portrait, comparisons, location, and marker on a
  session/character change. Reject delayed reader/API/asset results from the old
  session or zone generation. Loading and missing values never become zero.

The Character tab prioritizes name, world, power, movement, alignment, CR, skill
points, and current/maximum health and power as each field is proven. Resource
bars require compatible current and maximum values from the same character;
missing, stale, or invalid inputs cannot produce a live percentage. Show memory
readings separately from cached API values and comparison results. API identity
or an optional API portrait cannot establish which character is currently active
in memory. A portrait uses a placeholder when unavailable and is not a live game
render. Equipment, artifacts, and allies may appear as clearly sourced API
details; memory verification remains field-specific and is not implied.

Application polish is part of acceptance: consistent theme/spacing, readable
labels, visible keyboard focus, tab and keyboard navigation, status text as well
as color, scrollable/responsive layouts, and usable controls at tested UI scales.
Keep technical addresses and detailed errors in Diagnostics. Loading, empty,
partial, stale, and failure states must be designed for every tab. Save validated
UI preferences through the standard XDG locations and recover from malformed
configuration without crashing. Closing the window or choosing Quit stops
workers and saves preferences; the application must not keep reading invisibly.
Diagnostic export includes bounded error/compatibility metadata, with secrets,
character identifiers, precise locations, and raw memory contents excluded by
default. Preview the sanitized report before the user saves or shares it.
Provide an application icon, desktop launcher, setup help, and version/About
information as part of packaging. Normal DWM borders and controls remain in use.

## Map tab and live-location contract

First-release map scope includes both open-world and indoor/instance maps, as
requested. Maintain a coverage inventory identifying each supported area,
variant, floor/layer, asset, and calibration. Define the launch inventory during
Phase 0. The expanded user requirement is all instances with automatic live
area updates. Import all supported installed main overviews on demand; record
missing packages, unsupported formats, unproven layouts/floors and calibration
gaps explicitly. Universal live accuracy must not be inferred from import
coverage. A single outdoor demonstration does not complete the map feature.
Unproven areas remain visibly unsupported and instances cannot silently be moved
to a later feature phase.

### Location observations

- Discover the selected player's position, area/zone identifier, and any
  instance/layout/floor context needed to choose the correct map through bounded,
  read-only memory profiles. Prove that the coordinates belong to the controlled
  character rather than the camera, a target, or another entity. Record heading
  only if separately proven; otherwise use a directionless marker.
- Distinguish server/world identity from area/zone and instance identity. Do not
  assume Census world IDs identify maps, or assume axis order, units, origin,
  vertical axis, or global versus instance-local coordinates. Validate each on
  the actual game build using movement, landmarks, and area transitions.
- Bind the location sample to process/session, current character, zone generation,
  build/profile, timestamp, and validity. Recheck identity/zone around related
  reads and reject mixed snapshots. Reject non-finite/out-of-bounds coordinates,
  stale samples, ambiguous maps, and unsupported layouts; teleports and loading
  transitions need revalidation rather than a fabricated path between points.
- The inspected dcuobot-api character models expose no live position, zone, or
  floor fields. Treat these as memory observations without API corroboration;
  API availability must not gate a verified local marker. Do not assume another
  game's Census map endpoints apply to DCUO.

### Map assets, matching, and calibration

- Maintain a versioned map catalog separate from executable memory profiles.
  Each entry records proven zone/variant/layout matching keys, map dimensions,
  coordinate bounds, projection, floor/layer rules, asset version/checksum,
  provenance, and redistribution permission or local-only status. Bundle only
  assets with established permission; support documented local asset import
  where needed. Public visibility of an image does not establish permission to
  redistribute it. Do not commit proprietary game assets or personal snapshots.
- Calibrate the horizontal world coordinates into map-image coordinates, including
  origin, scale, rotation, and axis inversion as needed. Use enough independent
  landmarks to determine the transform (at least three non-collinear points for
  an affine transform), then validate at separate landmarks not used in the fit.
  Apply the same pan/zoom/resize transform to map and marker. Set accuracy and
  latency budgets from Phase 0 measurements before acceptance testing.
- Handle indoor maps by verified area/instance/layout and floor/layer, including
  overlapping floors and reused coordinates where present. Height alone is not
  proof of a floor unless validated for that map. Re-entering an instance must
  revalidate its mapping. Variable or ambiguous layouts are unsupported until a
  matching layout and transform are proven; never reuse a similar-looking map.
- Validate catalog entries and bound file size, image dimensions, texture memory,
  and asset loading. Missing/corrupt images or transforms produce a recoverable
  Map-tab error while Character and Diagnostics remain usable. Load assets off
  the UI thread and keep a bounded cache; no network image fetch per sample.

### Map interaction and failure behavior

- Automatically select the supported current area and floor, display their names,
  and draw a clearly visible player marker with last-update age. Include zoom
  buttons/wheel, drag-to-pan, Fit map, Follow player, and Recenter. Panning pauses
  follow until explicitly resumed. Keep controls accessible through the keyboard.
- Provide a floor/layer selector for multi-level maps and a supported-map browser.
  Clearly label manual browsing and offer Return to current location. A manually
  selected map/floor does not override location validity: show a live marker only
  when it matches the proven current context. Do not plot on an assumed floor.
- Remove the live marker immediately on character/session/zone transition and on
  invalidation, stale reads, or pause; reappear only after matching data and map
  are valid. An old map can remain for labeled browsing, never as a live location.
  Show distinct messages for waiting for location, loading, position unavailable,
  missing map asset, unsupported area/layout/floor, and calibration failure.
- Keep character observation running when another tab is selected. Reduce hidden
  map rendering work, keep the UI responsive, and resume from the latest valid
  sample. Never place an invalid marker at the origin or clamp it onto a map edge.
  Clicking the map changes only the companion view, never the game or movement.

Acceptance requires controlled routes and separate landmark checks in open-world
and indoor/instance maps, floor changes, instance exit/re-entry, character switch,
death/respawn, teleport/loading, and game restart. Synthetic fixtures must also
cover axis inversion, map transforms after zoom/resize, ambiguous floors, corrupt
assets, unsupported areas, stale data, and late results from the previous zone.
Record coverage and error/latency measurements per supported map. Map discovery,
assets, and calibration are still unproven; a decorative map or synthetic marker
does not satisfy the live-location milestone.

## Observation contract

Each field observation records its value, source, observation time, session
identity, executable/profile version, and validity. API comparisons additionally
record retrieval time and source freshness when known.

Represent read validity separately from API comparison:

- Read validity: valid, stale, unavailable, or invalid.
- API comparison: matched, different, freshness unknown, unavailable, or not comparable.

A successful identity comparison does not validate unrelated fields. An API
outage does not automatically invalidate a locally validated memory observation.
Never substitute zero for missing data or silently retain a previous character's
values after a switch. Clear comparisons when session identity changes.

## API integration

Use a configurable API base URL. The inspected service exposes:

- GET /v1/census/characters?name=...&worldId=...
- GET /v1/data/power-types
- GET /v1/data/movement-modes
- GET /v1/data/alignments
- GET /v1/data/artifacts
- GET /v1/data/allies

Preserve string identifiers and URL-encode lookup parameters. Require an exact
returned identity match: the current service can wildcard short names and select
the first result. Permit explicit world selection until automatic detection is
proven. Do not assume client object IDs equal Census IDs without evidence.

| Fields | Comparison rules |
| --- | --- |
| Name, world, character ID | Exact identity checks where equivalent IDs are proven |
| Power, movement, alignment | Explicit normalization through reference data |
| CR, skill points, equipment | Compare with freshness caveats and controlled changes |
| Maximum health/power, core stats | Compare only under documented comparable conditions |
| Current health/power, cooldowns, combat events, live position/zone/floor | Not verifiable through the inspected API |

The inspected API caches character lookups for five minutes and applies a
60-request/minute per-client limit. Upstream freshness can be unknown. Refresh
on identity changes and bounded schedules, not on every memory sample. Honor
Retry-After and use bounded backoff for network/upstream failures.

Current artifact responses expose identity but not ranks. Investigate equipment
slot semantics before trusting equipment comparisons. Missing timestamp, raw-ID,
or slot fields may justify additive changes in dcuobot-api; those changes belong
in that repository with its own validation.

## Memory profile requirements

- Determine process architecture and actual executable mappings at runtime.
- Key supported profiles by executable fingerprint and profile version.
- Resolve addresses relative to validated mappings; avoid fixed absolute addresses.
- Bound pointer traversal, string lengths, read sizes, and scanning work.
- Reject ambiguous signatures and unsupported builds.
- Check ranges, encoding, plausible values, and consistency across observations.
- Handle partial reads and torn snapshots; external reads are not atomic.
- Prevent PID reuse from binding old addresses to a different process.
- Test character switches, zone changes, death/respawn, and process restart.
- Prove player position and map-selection context independently of character
  identity; invalidate location on zone/instance/floor transitions as required.
- Preserve small sanitized fixtures; do not publish full process dumps.

Access failures must report the actual permission problem. Do not automatically
change ptrace policy, assign broad capabilities, or run the whole UI as root.
Any required access arrangement is a Phase 0 design decision.

## Nearby monsters and automatic combat (December 10 redesign)

### Capability and scope

The user selected configurable automatic combat inputs: attack, block, dodge and
abilities. The proposed loop is one shared read-only session reader -> coherent
combat observation -> pure range/rule evaluation -> expiring intent -> guarded
desktop executor -> newly observed outcome. Automatic execution starts disabled.
Observation and dry-run modes must work without sending input.

The current native sample contains experimental player position/resources and
recognized ground spawns, not proven monsters, hostility, current target, combat
cues, cooldowns or line of sight. The existing 250 ms sampling cadence and Broker
text hotkey backend do not prove reaction speed or combat-input support. Establish
each missing capability on the exact supported build before enabling its rules.
An observed health change is not proof of a cast, damage source or enemy intent.

Scope includes configured ordinary keyboard/mouse bindings, bounded holds and
the short directional chord needed for a configured dodge. Initial targeted
attacks and abilities use the player's proven current game target; sorting or
selecting a row in the companion never changes that target. Automatic target
acquisition, aim/facing control, navigation, chasing, rotations expressed as
arbitrary scripts, and unattended farming are excluded from this design. A
targetless defensive or area action requires its own validated action contract.

### Combat observation contract

Add a versioned combat observation to the existing selected-session pipeline.
Do not start a second reader or reuse the historical ground-spawn cache for live
combat. Separate optional monster discovery from collectible discovery so either
feature can be disabled independently.

| Record | Required information |
| --- | --- |
| Snapshot envelope | Process identity including creation time, exact build/profile version, session/character/world generation, sequence, capture start/end and expiry |
| Player state | Proven owner identity and position; independently valid resources, alive/dead, combat state, current target, input context and action readiness as available |
| Monster state | Session-local lifetime identity, world membership, NPC classification, hostility to the player, position, observation time and per-field validity; optional name, health, targetability and combat cues only when proven |
| Enumeration coverage | Source and bounds, visited/accepted counts, scan interval, complete/partial/truncated/unavailable state and reason |

Discover a bounded current-world actor source and prove its membership and
lifetime semantics. An allocated object, class name or damageable prop alone
does not establish a living hostile monster. Distinguish friendly/neutral NPCs,
other players, pets, props, dead actors and unknown entities. Keep unknown
classification visible in diagnostics but exclude it from hostile-action rules.
Do not infer player hostility from a static faction label alone.

An entity key must distinguish despawn and address/ID reuse within the session
using proven lifetime evidence. Names and raw pointers are insufficient. Recheck
owner, world, membership and identity around related reads; reject mixed captures
and mark independently missing fields unavailable. Capture duration and per-field
age count toward freshness; publishing a result must not reset its age. Rule
dependencies must fit a measured maximum skew and deadline.

Bound entries, pointer depth, string lengths, bytes/read, work/time per step and
retained roster size. Publish scan limits and preserve UI/resource responsiveness.
Discovery may be incremental, but actionable entities need fresh revalidation;
an old sweep is not current combat evidence. A missing entity in a partial scan
does not prove despawn, death or an empty area. Rules needing absence or exact
counts require complete fresh coverage. Fresh proven individual sightings may
support positive predicates despite partial discovery; show counts as lower
bounds and suppress rules whose required coverage is missing.

### Nearby and action range

Nearby NPCs uses Auto Combat Max range for discovery and display. Use the
largest enabled slot 2/3 range, limited by each rule's entry and hard limits.
With no enabled slots, use configured slots for preview. With no slot rules,
use the standalone display radius. Preserve selected identity outside the
radius without granting action or relationship evidence.
Prove coordinate axes, world units and player/entity positions in the
same coordinate frame. Compute center-to-center 3D distance in world coordinates;
show horizontal distance and vertical separation where useful. Until unit scale
is proven, label values game units. Reject non-finite inputs, overflow, different
world generations and incompatible coordinate frames. Screen/map pixels are not
distance measurements. A calibrated map is needed for map markers, not for
independently proven world-space distance.

Use distinct states: within configured proximity, outside proximity, action
range satisfied, and unknown. Proximity does not prove attackability, line of
sight, facing, shared floor, path reachability or effective ability range. An
action requires a proven native range/eligibility signal or a separately
validated action-specific geometric policy including relevant vertical, target
geometry, facing and obstruction constraints. If the required discriminator is
unavailable, keep that action in dry run. Never attack through a wall or onto
another floor merely because horizontal distance is small.

Give range-entry/exit thresholds hysteresis and configurable dwell time to avoid
boundary chatter. A wider exit threshold may retain a display/rule latch; it
must never authorize input beyond the action's hard range limit. Apply a measured
position uncertainty margin and recheck range immediately before dispatch.

The user-scoped local ability test requests ordinary slot 2/3 casts against the
current native hostile/targetable NPC within each loaded definition's declared
range. It rechecks 3D geometry, cooldowns, costs, bindings and input context before
every activation. The December 10 follow-up replaces desktop key broadcasts with
original in-process ability events. Native activation remains disabled until the
complete event lifetime/release contract is proven. Passive line of sight and final client/server cast acceptance are
not established by that geometric check. Label these as cast attempts, keep
outcome unknown without corroborating game evidence, and do not extend this
limited test to reactive defense, automatic targeting or general combat support.

### Rules and action contracts

Rules are bounded declarative configuration, with an enabled flag, name,
priority, predicates, action, minimum interval, trigger/rearm policy and required
observations. Missing, stale or unknown inputs produce unknown, which cannot
authorize an action even when negated. The evaluator has no memory-reader,
network or desktop side effects and is replayable with a supplied clock.

Illustrative rules below are targets for configuration, not enabled defaults:

| Condition | Proposed action | Additional evidence required |
| --- | --- | --- |
| Current target is a living hostile monster within the attack's validated range | Attack binding | Exact current-target match, targetability, eligible player/input state |
| A proven incoming attack cue calls for blocking | Bounded block hold | Cue semantics, defensive eligibility, hold duration and release contract |
| A proven hazard cue calls for evasion | One bounded dodge chord | Cue timing, configured direction, dodge readiness and safe key composition |
| Configured player-health threshold or target condition is met | Configured ability binding | Correct ability/slot mapping, resources, readiness and target contract |

Each action declares tap/hold/chord semantics, binding, maximum duration, minimum
repeat interval, target requirements, interruptibility, incompatible actions,
required game state, and observable outcome/timeout. Configured bindings must
match the player's actual game controls. Changing loadout, bindings or profile
invalidates relevant contracts and requires revalidation. Local rate limits are
not proof of a game cooldown; unavailable cooldowns or animation locks cannot
silently become ready. Do not guess a block/dodge window from animation names.

Resolve competing rules deterministically: Stop/invalidation first, then eligible
defensive actions before offensive actions by default, then configured priority
and stable rule ID. Validate conflicts and preemption; a new action cannot leave
an old hold active. Threshold rules fire on entry and rearm only after a valid
reset condition; repeating attacks require explicit bounded repetition policy.
Evaluate new observations rather than replaying a stale decision at every UI
frame. Maintain at most one active action and one pending intent, replacing or
discarding obsolete work instead of building an input backlog.

An intent records rule/config version, observation sequence, expiry, action,
session/world/character generation, target lifetime key when needed and the
evidence used. Revalidate its dependencies immediately before every new press
and during holds. A fresh observation need not have the identical sequence, but
must still establish the same intent and target within its deadline. Expired,
conflicting or superseded intents are discarded without retry. Report separately
planned, suppressed, OS-delivered, game-confirmed, failed and outcome-unknown.
No observed outcome means unknown; it must not cause an unbounded retry loop.

### Execution and lifecycle

Provide Off, Observe, Dry run, Armed, Suspended and Fault states. Observe shows
monsters/range; Dry run also explains proposed/suppressed actions. Arm with an
explicit session toggle or configured hotkey, validating the selected game before execution, after
valid configuration, fresh observations and a working emergency-stop binding.
The companion provides visible armed status and Stop regardless of selected tab.
Tab switching shares the same state and never creates extra readers/executors.
Persist configuration, never requested-on or armed state. Ordinary startup
requests guarded activity only, independently of NPC display settings. Reconnection may
recover an already requested-on native session under the rules above.

The executor verifies exact process creation identity/build, selected game window
or proven Gamescope ownership, observation freshness, matching
target, eligibility and user-input context. Chat, menus, Broker, loading, cutscene,
death, respawn and other non-gameplay states inhibit combat; unknown input context
also inhibits it. Prove these gates rather than assuming a focused game accepts
combat keys. Desktop-input paths require foreground focus; the authorized native
background path binds the selected process/window without that prerequisite.
Never move focus or type into another window to make a rule run.

Use one input coordinator for combat and existing Broker workflows. They are
mutually exclusive; requesting either while the other owns input fails visibly
until it is stopped. Emergency Stop preempts both. Detect conflicting physical
keys/modifiers and yield according to the backend's proven ownership policy.
Never release user-held keys as a general cleanup strategy.

For desktop-input paths focus loss, and for all paths pause/disconnect,
stale/invalid prerequisites, target loss, unsupported
build, character/world transition, configuration changes and input errors cancel
pending work and release executor-owned inputs. For the authorized native slot
2/3 session, proven pre-dispatch interruptions enter a cooldown and automatically
rearm only with fresh evidence while requested-on intent remains set. Uncertain
native results require reconciliation before new inputs: retire the previous
native host, prove its Windows process lifetime has ended, and obtain a new
top-level game-thread observation proving both slot inputs released, an empty
input queue, normal gameplay and all enabled abilities ready with resources.
Recovery observes only; it never replays an old intent, drains the queue or
changes cooldowns. Wait at least one second between recovery attempts and require
a newer coherent capture after successful proof. Unknown proof keeps waiting.
Dispatch expiry cancels pending execution; a separate bounded acknowledgement
wait preserves a valid late result. Off and emergency Stop always cancel
automatic rearming. Releases are cleanup and must remain possible when a new
press is forbidden. Show the waiting/hold reason separately from the on setting.

Every hold has a deadline and watchdog independent of UI repaint and reader
progress. Stop handling must remain responsive during blocked reads/input calls.
Test partial-send failure, shutdown and executor faults, and establish how owned
inputs are released after process failure on each backend before enabling holds.
If reliable hold cleanup cannot be established, declare block/other held actions
unsupported there. Do not claim OS dispatch atomically guarantees game execution
or eliminates the focus-change race; measure and document backend limits.

### Presentation, evidence and acceptance

Combat shows monster name/type when known, distance and its units, hostility,
target/alive/health/range states when proven, observation age and discovery
coverage. Keep geometric proximity separate from action eligibility. Show the
selected rule, planned action, last outcome, suppression reason and Stop. Default
rules to disabled, support validated editing, and explain unsupported fields.
Map monster markers are optional and obey the existing context/calibration gates;
historical ground-spawn markers never become combat targets.

Use a bounded in-memory decision log with sanitized opt-in export. Do not persist
raw pointers, monster/player routes, personal snapshots or raw memory. Census/API
reference data cannot establish live monster state or combat readiness; API
outages must not block independently valid local observations.

Before implementation acceptance, record numerical scan/capture, field-age/skew,
decision-to-dispatch, emergency-stop/key-release and game-overhead budgets per
supported build/backend. Validate them before enabling actions; do not choose
passing budgets after measuring the acceptance run. Slow sampling may support
observation while leaving reaction-based rules unsupported.

Required evidence follows the combat stages in ROADMAP.md: synthetic corruption,
range and rule replay checks; isolated desktop tap/hold/chord, cleanup and input
arbitration checks; then separately authorized paired live observations and
bounded action checks for each supported platform/binding. Include hostility
changes, friendly NPCs/pets/props, address reuse, walls/floors, target switches,
chat/menu focus, death/respawn, loading, restart and stale/partial captures.
Offline success cannot certify monsters, range, combat cues or live inputs.

## Later features

Personal DPS, per-ability damage, critical-hit rate, timed parses, fight history,
and personal bests are candidates after reliable event acquisition is proven.
Combat-log support may complement memory observations. Deduplicate overlapping
sources and handle log rotation, truncation, and session boundaries.

Group metrics, cooldowns, buffs, and automatic Nth Metal tracking require separate
source discovery. Do not infer DPS from sparse health samples or label damage
ticks as confirmed ability casts. Manual timers must remain labeled manual.
Cooldowns or combat cues used by the combat redesign require their own field
proof before the dependent action is enabled; listing them here does not defer
that proof while allowing automatic execution.

## Open decisions

- Exact DWM-Titus revision, game display mode, and chosen companion monitor/tag
  on the initial Fedora/X11 target.
- Launcher, Wine/Proton version, game build, architecture, and install location.
- Exact first-release map inventory across open-world and indoor/instance areas,
  asset sources, and independently proven map/floor selection and calibration.
- Priorities for optional character details beyond the core identity/live fields.
- Memory-access arrangement if normal process permissions deny reads.
- UI/backend choice following the feasibility experiment.
- Minimum usable window size, tested UI scales, field staleness thresholds, and
  measured memory/rendering/map accuracy and latency budgets.
- Distribution: AppImage/RPM for Linux x86_64 and per-user EXE installer for
  Windows x86_64. License: GPL-3.0-only (user-selected October 26).
- Combat discovery/lifetime and target/context/cue sources on the supported
  build; coordinate units and per-action range/eligibility proof.
- Actual loadout and input bindings, rule thresholds/radii/priorities, supported
  tap/hold/chord backends and measured freshness/reaction/stop budgets. No action
  defaults are enabled while these are unresolved.

## References

- [DCUO-Assistant release notes](https://github.com/265ada/DCUO-Assistant/blob/master/RELEASE_NOTES_v1.2.0.md).
- [API source](https://github.com/DCUOBot/dcuobot-api).
- [process_vm_readv](https://man7.org/linux/man-pages/man2/process_vm_readv.2.html).
- [Yama access restrictions](https://docs.kernel.org/admin-guide/LSM/Yama.html).
- [Window behavior](https://docs.rs/winit/latest/winit/window/struct.Window.html).
- [DWM-Titus configuration and window rules](https://dwm.christitus.com/configuration.html).
- [winit X11 window attributes](https://docs.rs/winit/0.30.13/winit/platform/x11/trait.WindowAttributesExtX11.html).
- [Xlib window attributes](https://www.x.org/releases/X11R7.5/doc/libX11/libX11.html).
- [DCUO Census collection index](https://census.daybreakgames.com/get/dcuo:v1/).

## Original nearby collectible slice (superseded by the ground spawn layer)

A user-requested map marker may show the currently exposed nearby blue
magnifying-glass interaction candidate when exact-build, reflected field,
object/world identity and finite position checks pass. Bind it to the same fresh
session/area observation and map projection as the player, but label it separately
as experimental. Missing/changed candidates hide the marker. This does not prove
all collectibles, collection availability, floors, or persistent spawn coverage.

## Exposed ground spawn layer

The Map tab provides a persisted Ground spawns toggle, off by default. When on,
bounded background enumeration discovers recognized live ground spawn actors
exposed in the current world, beyond the nearby interaction candidate. Each
new observation requires current lifetime, world, identity and position validation.
Last-seen locations use the cached-spawn lifetime below and retain map/context/
profile bounds; the player continues to require fresh observations. Turning off disables this
optional discovery and hides markers immediately. Discovery reports progress and
limits; never equate loaded objects with every spawn in an entire zone. Recognized
marker definitions include the installed magnifying-glass color variants and
question-mark/seasonal markers; ordinary damageable props are excluded.
No collected-state inference, game interaction or persistent location database.

The ground spawn layer also recognizes the observed exobyte definition/package
pair and distinguishes it with an orange diamond. Generic effect names from
other packages remain excluded. The same live actor and freshness gates apply.

## Cached spawn locations

At user request, retain validated ground spawn locations in a bounded in-memory
cache for the current process/character/world/area. Partial scans, streaming
changes and missing samples must not erase last-seen locations. Cached markers
are explicitly historical, not currently available or fresh actor observations.
A confirmed area, character or session change clears the cache. Toggle off hides
it and stops discovery; toggling on in the same context restores cached markers.
Do not persist locations to disk. Keep player freshness rules unchanged.

User refinement: remove a cached location only after two consecutive complete
scans fail to detect it. Partial/interrupted scans do not count; a new detection
resets the miss count. Native worker owns completed-scan evidence in native.rs;
cache worker owns expiry tests and integration.

## Map-focused presentation

The Map tab dedicates most of the window to the map. Keep essential navigation
and the ground-spawn toggle visible. Experimental evidence, scan status, map
source metadata, import setup and calibration are available on demand in
default-hidden Log and Map details windows, without resizing the map canvas.

## Conservative pickup filtering

Ground-spawn discovery accepts only explicit blue/green/gold collectible
definitions in their expected package. Shared FXSM103 damageable effects and
unverified event variants are excluded. Exo-material detection remains unavailable
until an exo-specific discriminator is validated; a generic effect is insufficient.
Keep the two-complete-miss cache rule for accepted pickups.

## Audio-free area identification

The observed MGOT103_ALT_US world may omit the audio stream. Resolve it to the
installed MGOT103 map only with a validated world ownership chain and matching
visible designer data. Reject conflicts, unknown aliases and changing ownership.
Retained map backgrounds during unavailable area evidence must be labeled
last-known rather than implying they are current.

Map loading preserves the current in-session zoom and enables Follow player on
successful image load. Fit and manual panning remain explicit user controls.

## Exo-material effect evidence

Exo-material discovery additionally requires an actor-owned ParticleSystemComponent
using FXGEN109_FX_BAUBLE_CRAFTING in package DFXGEN109, along with the observed
FXSM103 definition/package. Validate reflected component links, asset identity,
bounded membership and read stability. The generic effect definition alone stays
excluded; missing or ambiguous evidence does not become an exo marker.

## Character On Duty feat checklist

Select one category at a time: Solo (default), Duo, Group (four-player) or
Raid (eight-player). Scope the catalog, counts and mission list to that category.
Preserve search, faction and Show done across switches. Count a shared feat ID
once per summary and include it in every applicable mission.
Rank missions by remaining feat points descending. Sum known rewards
for confirmed incomplete feats after faction and eligibility filtering, before
search or Show done. Unknown totals sort last. Break ties by Normal entry CR
(level-30 entries first), then name. Show each mission total, feat reward and
requirements. Completed feats are hidden by default with a Show completed toggle.
With a supported connected game, completion comes from character-owned native
feat rows and client definitions. Bind the native manager's current entity to the
controlled pawn, recheck entity identity and all structural/status evidence, and
keep account-only completion distinct. Match catalog entries through a sourced ID
or an unambiguous exact trimmed title and reward. Duplicate title/reward matches
require a unique exact trimmed requirement/description match; sourced ID and
reward checks still apply. Do not use fuzzy title matching. Ambiguous or unsupported definitions
remain unknown. Refresh only while Character is visible, on the existing session
reader, with byte/time limits and no game calls or writes. Cooperatively read and
publish fresh physics during longer feat scans so the physics freshness deadline
continues to apply; do not retimestamp old coordinates. Discard expired physics and
changed-session evidence. Retain character feat knowledge separately from expiring
physics samples: merge new observations without removing established rows during
refresh gaps. Clear it on a known owner or connection change. Apply the selected
cached API faction consistently to this checklist, explicitly as a faction filter
and not as proof of live character identity. Persist an explicit All/Hero/Villain
filter across app launches. Newly selected API characters seed it, users can
override it, and connecting a process preserves the separate API reference. The live list is explicitly for the current game
character and never combines statuses with a separately selected API character.
Cache decoded definitions and confirmed character completions within the
PID/build-bound reader. Reuse definitions while their archive signature is stable
and skip completed-row traversal while its tree signature is unchanged. Retain
confirmed completions monotonically for the same native owner; validate dynamic
unfinished rows and newly completed IDs. Commit cache updates only after stable
rereads, invalidate on owner changes, and preserve the cache across tab switches.
Do not persist native addresses or infer a Census identity from native entity IDs.
Without live evidence, use sourced IDs and the fully fetched Census completion
set for the selected API character. Missing IDs and failed retrieval are unknown,
not incomplete. API selection does not prove the currently controlled character. Keep catalog coverage and source
freshness explicit; an empty mission list must not imply no feats exist. This
scope does not include spending skill points or performing game actions.

## Broker extension

Add a Broker tab comparing observed own listings against other sellers for the
same proven item identity. Public Census and dcuobot-api currently expose no
verified broker listing or price endpoint. Read the supported client's active
listing cache using the existing single read-only session worker. The user has
authorized an Update prices button using normal Broker search controls. Never
automate purchases, cancellations, or sales.

Retain observed listings within the bound session and character; show observation
age and partial coverage. Absence from a page is not evidence a listing sold.
Prove ownership from the controlled character and native seller fields. Show total
asking prices; unit comparisons require independently proven stack quantities.
Do not claim complete market coverage or complete My Wares from an active query.

### Update prices

A user-triggered button queues distinct observed owned item types and scans them
sequentially through normal Broker controls. Record the lowest matching competing
total on each observed response, then advance. Preserve explicit partial coverage;
unproven empty or unrelated responses time out without inventing a price. Provide
progress and Cancel. Stop on session/character changes, lost game focus, changed
window geometry/layout or timeout. No injected code or game-memory writes.

Initial input support is the locally verified 2560x1440 Broker Browse layout,
with the user confirming All categories and Price Ascending before starting.
Bind the target window to the selected process or its gamescope ancestor. Capture
a Broker header anchor at preparation and require it unchanged before subsequent
input. Unsupported layouts must fail clearly, never guess click locations.

### Superseding transport decision

After the normal-controls prototype encountered forced cursor capture and a
checkbox click that did not register, the user explicitly requested switching to
in-process injection. Keep the Update prices queue/progress/Cancel requirements,
including Usable by me disabled. The normal-controls adapter is an unaccepted
prototype and is not the release target. In-process execution is under investigation;
no live injection is validated. Existing readers remain read-only. Prove the exact
search ABI, owned arguments, lifetime and safe execution-thread context before any
live injected call. Never invoke transaction actions or unrelated game functions.

## Automatic Broker selection and paste hotkey

No manual arm button or item dropdown. While the companion Broker tab is active,
observe the supported English 2560x1440 game window. On other tabs, keep only a
shortcut listener running; a press starts bounded screen/listing work. Return to
idle after the action/search completes or expires, retaining a prepared price
without background screen/listing reads until the next press. Exact high-confidence OCR
of Tradable Inventory and two consecutive selected-name observations provide the
selection; this is screen evidence, not a proven native UI pointer. Changes clear
the previous item price. A bounded background monitor captures only small regions
and does not persist pixels. Missing/ambiguous layout or stale screen disables input.

Ctrl+Shift+P replaces the manually focused search field with the selected name, with
no Return. After a settled memory baseline and confirmed Usable by me OFF baseline,
the user runs the search normally. Require a newer response token, exact name,
unique item/quantity, quantity candidate one, resolved names and fresh memory. Copy
lowest observed total minus $1 once (including own offers). Only on returning to
the same selected item in Tradable Inventory does Ctrl+Shift+P replace Sell Price
with that stored amount, without Return. Never submit a listing or move focus.

Selected inventory quantity is not read: this supports single-item pricing only,
with final user verification. All/Price Ascending remain user setup requirements.
Response waits and prepared price expire after 120 seconds. Input workers remain
bounded and automatically renewed while eligible, not manually armed. Pausing,
disconnecting, owner changes or uncertain screen stop input. Changing companion
tabs preserves an active bounded shortcut workflow; it does not enable continuous
Broker screen/listing work outside the Broker tab. Existing exact build/session/focus/keymap/modifier guards remain. Runtime
screen reading requires Tesseract with English data; OCR failures are explicit.

## Audio-free MMET110 context

The observed MMET110 world may also omit audio. Match its sole exact visible
MMET110_DESIGNERDATA signal with the validated WorldInfo (instance 2),
PersistentLevel, TheWorld and MMET110 Package ownership chain (other instances 0).
Retain independent exact Gotham alias behavior; reject unknown worlds, conflicting
signals or changed ownership. This identifies an area, not a floor or calibration.

## Wiki item contribution

The companion supports read-only capture of equipped and loaded catalog
item definitions for dcuo-wiki.com. The exact-build selected-session reader bounds
cache batches to 50 IDs and rechecks character/source identity. Manual contributions use preview and explicit Send. With a saved wiki token,
automatic contributions scan loaded catalog IDs in bounded batches at least 90
seconds apart, check the wiki for unknown identities and upload only those IDs.
The wiki enforces missing-only writes atomically, including concurrent contributions.
Known identities are skipped; this does not upload arbitrary Census record types.
Automatic work runs on all tabs, can be paused, and requires a fresh matching
character/session. Session/token changes discard pending checks; failures back off.
Old servers without the missing-only capability cannot enable automatic uploads.
Definition fields and exact decoded artwork may create/update
substantive wiki item pages; existing source mappings retain their articles.
The token grants item contributions only. Complete tokens are saved separately
from preferences and restored on startup: user-bound DPAPI encryption on Windows,
and a user-owned 0600 file in a private 0700 directory on Linux. Clear token
removes the saved copy; failed saves/deletions remain visible. No raw memory,
addresses, chat, positions or personal snapshots are uploaded or committed.

Equipped levels/effects/base stats remain separate by character/world/slot/itemID;
base stats do not claim socket or conditional bonuses. Missing fields/icons remain
explicitly unavailable. Names/enum IDs alone do not create empty articles. Icon
resources resolve exact GFX symbols and texture exports, never positional/name
inference. See the wiki docs/overlay-item-capture.md for API/version/limits.

Wiki token onboarding uses the authenticated wiki response for the linked
character/world and equipped item IDs, including known names. Pasting a complete token loads that
account data once without requiring a separate character-reference lookup or a
running game. Capture still requires a fresh supported selected session, and its
memory-read character name must match the linked wiki character. Loading gaps
clear capture previews, not the fetched account target. Manual publication uses explicit Send after a valid preview. Automatic catalog
publication uses the same character/build/freshness validation and a separate
missing-only API contract. Show actionable reasons for unavailable actions.

## First cross-platform 0.1 release

Support Linux X11 x86_64 and native Windows 10/11 x86_64. Preserve shared read-only
profiles and per-field provenance. Windows uses process creation time, query/read
handles and mapped-image verification; never elevate privileges automatically.
Use normal decorated Windows windows, platform-native user config/cache paths,
and the same explicit Broker/wiki action boundaries. Package AppImage, RPM and
per-user EXE installer on GitHub with checksums and GPL-3.0-only source. Do not
bundle proprietary game files, imported assets, user data or credentials. Windows
live game/installer acceptance is user-assisted; CI cannot imply live game proof.
