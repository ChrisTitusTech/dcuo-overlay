# Phased roadmap

Phase 0 is underway; no phase has met all exit criteria. See
[current evidence and blockers](docs/phase-0.md). Each phase produces a reviewable commit
and evidence against its exit criteria. Discovery results may narrow supported
features; record that explicitly rather than marking unproven features complete.

The user requested continuation to a verifiable application. A bounded vertical
slice now integrates session/build diagnostics, exact API reference lookup and
experimental memory-name search. This exercises parts of Phases 1 and 3 while
Phase 0 live profile/map discovery remains open; it does not certify those phases.
See [user verification and remaining gates](docs/verification-slice.md).
The merged map slice adds experimental native resources/position, a local map importer,
Gotham live preview, independent API work and persistent application settings.
See [live map evidence and remaining gates](docs/live-map-preview.md).
Offline hardening adds bounded API cache/retry, opt-in exact-build reconnect,
cancellable import, calibration provenance and reversible local packaging.
[Offline evidence](docs/offline-hardening.md) keeps remaining live gates explicit.
The resumed live slice adds automatic on-demand imports for installed areas
(all 313 main overviews decode and cache successfully), including indoor maps. The user confirmed MHDT0107
map/marker movement; other indoor routes, quantitative accuracy and floors remain
open. See the updated [live map evidence](docs/live-map-preview.md).

The December 10 redesign adds the nearby-monster and automatic-combat track.
The user subsequently authorized implementation and local test deployment.
Experimental observations, rules and guarded input infrastructure now exist;
the selected first live profile is key 2 Birds' Blitz and key 3 Gravity Well.
Existing phase acceptance gaps remain open and released packages are unchanged.

## Development worker execution

Use extra `gpt-6.1-sol` workers when a phase has independent work that benefits
from parallel execution or a separate review. Explicitly select that model when
spawning; report unavailability rather than silently substituting another model.
Use no more than three extra workers alongside the lead, and respect lower
runtime limits. This is a ceiling, not a quota: small edits and work waiting on
the same dependency remain serial. The lead schedules all workers, including
reusing an existing worker for a follow-up, with no nested delegation.

Before spawning, record the assignment in TASKS.md: authorized phase, deliverable,
prerequisites, owned files, shared interfaces, required checks, and stop point.
The lead creates shared scaffolding and agrees observation/session/map/API
contracts before dependent implementation. Workers own disjoint files and request
changes to shared contracts through the lead. The lead owns shared manifests and
lockfiles, module wiring, integration, plan/status updates, and Git operations.
Workers return changed files, check commands/results, and unresolved limitations.
Concurrent checks must not modify the same generated files or output directories.

| Phase | Suitable worker assignments | Prerequisites and lead-owned work |
| --- | --- | --- |
| 0: Feasibility | Managed X11 prototype; bounded reader prototype/offline decoder review; map source, coverage, and calibration research | Coordinate prototype interfaces and files. One operator performs live reads, routes, restarts, and desktop experiments; workers analyze recorded sanitized evidence. Select the backend only after live evidence. |
| 1: Foundation | Configuration/diagnostics; replay fixtures and error-path tests; application shell/tab presentation | Lead creates the Rust package and shared types first, and owns module wiring and CI. Shell work can use labeled fixtures while discovery continues. |
| 2: Memory | Character-field decoders; location/context decoders; independent profile and regression review | Establish identity/session contracts first. Live discovery and profile promotion remain coordinated; each field needs its own evidence. |
| 3: API | Transport/cache/retry; normalization/comparison; independent stale-response and failure-path tests | Agree typed responses, exact identity matching, and session binding first. Lead integrates refresh scheduling and live comparison. Changes in dcuobot-api require their own authorized scope. |
| 4A/4B: Application | Character presentation; map catalog/projection/view; settings/diagnostics/accessibility | Assign separate modules after session and map contracts stabilize. Lead integrates shared controls, cancellation, session invalidation, and background lifecycle before full live acceptance. |
| 5: Hardening | Packaging/help; map coverage and asset-permission audit; independent diagnostics/regression review | Lead runs integrated release gates and live smoke tests, records remaining gaps, and handles any explicitly authorized publication. |
| 6: Optional features | Separately selected analytics or quality-of-life features and replay tests | Confirm feature priorities and event contracts first. Lead owns shared ingestion, deduplication, and session boundaries. |
| C0-C4: Combat | Offline field/lifetime research; pure range/rule evaluation; isolated input backend validation; independent review | Follow the combat gates below. Lead owns shared observation/intent contracts, one live operator, integration and plan/status. No implementation or live input belongs to this specification revision. |

Choose only the assignments needed for the current phase, and divide tests from
implementation only when their contracts and files are independent. A worker may
review a coherent completed change without editing it. The lead inspects all
results, resolves conflicts, runs relevant integrated checks, and commits only
accepted changes. Record worker evidence and remaining blockers in TASKS.md;
a worker's success report does not replace phase exit criteria.

Do not run competing live discovery or acceptance experiments against the same
game session. Game interaction and desktop/setup changes retain their existing
authorization requirements. Parallel fixture-based UI/API work cannot establish
live memory or map feasibility, and no worker may advance past a plan-only stop
point. Development workers are distinct from runtime application workers: the
application still shares one session model and must not duplicate readers.

Model selection follows the [OpenAI subagent guidance](https://learn.chatgpt.com/docs/agent-configuration/subagents).
Use explicit selection for this project; no global model-setting change is needed.

## Phase 0: Linux and Wine feasibility

Record the target Fedora/X11 machine, running DWM-Titus build, monitor layout and
scaling, chosen companion monitor/tag, launcher, runtime, display mode, and game
build. Identify the correct process and mapped executable. Prototype a bounded
read of a known character value and a normal managed companion window on another
monitor following the SPEC.md contract. Determine a workable process-access
arrangement.

Create the main window with `override_redirect=false`, normal window type, and
stable class/instance/title properties. Prove DWM placement and ordinary window
interaction, then document an optional monitor/tag rule for repeatable startup.
Record any required setup change and its rollback before selecting the backend.

Investigate map feasibility alongside the bounded identity experiment, with
parallel offline analysis and a single scheduled live operator as described
above, without building the full map UI. Prove controlled-player position and
enough zone/instance/floor context to distinguish one open-world area and one indoor
instance, including exit/re-entry. Identify usable map assets and calibrate an
initial transform against independent landmarks. Record the broader first-release
coverage inventory for both categories, asset provenance, unresolved readers,
and preliminary accuracy/update-latency budgets. A pair of prototype maps is
feasibility evidence, not a claim that the whole inventory is supported.

Exit: repeatable reading across three game launches and demonstrated companion
behavior on the target two-monitor desktop. Select the initial backend only from
this evidence. Record a map feasibility result and remaining coverage gaps, with
the following window checks:

- Locate the main window with `xwininfo` or `xwininfo -root -tree`. Run
  `xwininfo -id 0xWINDOW_ID` and require `Override Redirect State: no` on initial
  display, reopening, and any main-window recreation.
- Run `xprop -id 0xWINDOW_ID WM_CLASS WM_NAME _NET_WM_NAME _NET_WM_WINDOW_TYPE _NET_WM_STATE`
  and verify the stable identity and normal window type. Confirm DWM manages
  tiling/floating, borders, resize, monitor/tag movement, and focus cycling.
- Place the game and companion on different monitors. Verify placement on
  relaunch and keep live updates visible while the game has focus in windowed,
  borderless, fake-fullscreen, and real fullscreen modes. Record any game pause,
  minimization, or focus-switching limitation instead of assuming simultaneous
  keyboard focus. Refreshes must not steal focus or change stacking.
- Exercise normal pointer, scroll, and keyboard input in the companion, then
  return to the game. Switch tags, minimize/restore or exit the game, and restart
  it. The companion follows its own DWM visibility and reports session state
  without automatically hiding or leaking previous-character values.
- Resize/tile the companion, change resolution/scaling, and disconnect/reconnect
  its monitor. Require readable layout and a reachable fallback window. Verify
  rendering with and without Picom, without special compositing rules.

Automate X11 attribute and UI/session-state regression checks where useful. A
nested X server or synthetic window test does not replace live DWM-Titus and
Wine/Proton acceptance evidence on the two-monitor setup.

If a memory, window, or map experiment fails, document the specific blocker and
the next bounded experiment. Do not build the full UI around an unproven backend
or claim live maps from placeholders. Independent shell/character work may use
fixtures while map discovery continues, but the map milestone remains blocked
until live location and usable calibrated assets are demonstrated.

## Phase 1: Rust foundation

Create the Rust package, module boundaries, configuration, diagnostics, typed
observations, lifecycle states, and replay mode. Add CI for the actual package.
Install required development tools and prove build, lint, and tests work.
Add the managed application shell with Character, Map, and Diagnostics tabs,
shared session header/status, connection controls, Settings, and Help/About/Quit.
Use clearly labeled synthetic replay data for offline UI work. Define versioned
location observations and map-catalog schemas with bounded asset validation.

Exit: fixtures drive state without the game; malformed input, absent processes,
character switches, and network failures do not crash or leak old session data.
Every tab has loading/empty/error states, keyboard navigation, and one shared
session model. Tab changes do not spawn duplicate readers. Configuration errors
are recoverable, and closing the application cancels background work.

## Phase 2: Stable memory observations

Discover identity first, then investigate CR, skill points, maximum/current
health, and power. Discover controlled-player position and the zone/instance/
layout/floor context needed by the map inventory. Build executable-specific
profiles with bounded reads and explicit unsupported-build behavior. Validate
through controlled in-game changes, routes, and separate landmark observations.
Treat heading as optional until independently proven.

Exit: every supported field has evidence across launches and transitions, plus
decoder regression fixtures. Invalid profiles disable their readers. Record
undiscovered fields as unsupported rather than implying complete coverage.
Location evidence must distinguish player from camera/target coordinates and
cover open-world and indoor/instance transitions, vertical/floor changes,
teleports, death/respawn, and repeated instance entry. Reject mixed or delayed
samples across session/zone changes. Identity success does not certify location.

## Phase 3: API cross-verification

Implement exact identity matching, normalized field comparisons, cached reference
data, independent refresh schedules, bounded retries, and visible freshness.
Evaluate API contract gaps and implement only necessary additive changes in the
API repository when that work is authorized.

Exit: tests cover correct/wrong identities, short-name ambiguity, stale equipment,
unknown freshness, outages, and rate limiting. A live comparison records actual
API responses and controlled observations without publishing personal snapshots.
The current-character view remains useful with the API offline; verified local
position updates continue independently. Optional API portraits/details must
never bind a previous or merely searched character to the active memory session.

## Phase 4: First usable companion window

### 4A: Application shell and current character

Integrate the Phase 1 shell with the proven memory readers and API comparisons.
Deliver current-character identity, live resources, and supported stats with
explicit per-field status. Finish session selection, connect/disconnect, pause/
resume, reconnect behavior, settings, diagnostics, help, and orderly shutdown.
Add responsive layout, adjustable UI scaling, a consistent theme, application
icon, and saved preferences while respecting DWM placement and input.

Exit: no-game, ambiguous-session, access-denied, unsupported-build, loading,
character-switch, partial-read, API-offline, and restart scenarios have useful
UI states and recovery actions. Keyboard-only use and all tabs work at the
declared minimum window size and tested UI scales. No old-character values or
asynchronous results appear in a new session.

### 4B: Live Map tab for both map categories

Implement the catalog, asset loading/cache, verified world-to-map transforms,
zone/layout/floor selection, and marker from the same session model as Character.
Add zoom/pan, fit, follow/recenter, floor selection, and labeled map browsing.
Support the declared first-release inventory across open-world and indoor/
instance maps; publish coverage and unresolved areas without implying all maps.

Exit: live controlled routes and independent landmarks meet the agreed error and
latency budgets on every supported map/layer. Test floor overlap, instance
exit/re-entry, zone loading, teleport, death/respawn, character switch, and game
restart. Stale/paused/invalid/ambiguous location hides the live marker; wrong-map
browsing cannot display it as current. Missing/corrupt assets and API outages do
not break Character. Synthetic tests cover projection/zoom/resize, invalid
coordinates, old-zone results, and catalog/asset limits. A fixture-only map cannot
complete this stage.

Combined exit: a full play session passes the Phase 0 companion checks with both
tabs and demonstrates character switching, reattachment, and recovery. Measure
CPU, memory, location-update latency, and game frame-time impact against the
Phase 0 budgets, including Map visible/hidden and API offline. Record visual
acceptance evidence for ordinary, empty, loading, stale, and error states using
synthetic or sanitized data. Set budgets before validation, not after results.

Milestone: a complete managed companion application on another monitor showing
the current character and its live location on supported open-world and indoor/
instance maps, with independent per-field API cross-verification.

## Phase 5: First-release hardening and packaging

Package the Character/Map application before optional combat features. Test the
supported launcher/desktop matrix, extended sessions, scaling, outages, restarts,
unsupported game updates, map coverage, and monitor-disconnection recovery.
Provide a desktop entry and icon, version/About/credits, setup and troubleshooting
help, XDG data/config/cache locations, diagnostic export, and profile/map controls.
Document DWM-Titus monitor/tag setup and any setup rule with rollback, plus map
asset installation, source permissions, versions, calibration, and supported areas.

Exit: build, formatting, lint, tests, and documented live smoke tests pass for
both Character and Map. Verify desktop launch/close, install/uninstall, malformed
configuration recovery, and rollback of package/profile/map-catalog versions.
Review bundled asset permissions and diagnostic redaction. Disable affected
readers/maps on unsupported updates while preserving independently valid features.
Publishing the first release still requires explicit authorization.

## Phase 6: Later combat and quality-of-life features

These optional features do not block the Character/Map first release. Confirm
priorities before selecting features. Evaluate combat logs as a source
for personal analytics, with memory supplying proven live context. Add personal
DPS, ability breakdowns, crit rate, fixed-duration parses, history, and personal
bests incrementally. Evaluate LFG reminders, Nth Metal tracking, and a chat-length
helper separately according to available sources.

Exit: recorded encounters reproduce expected totals and duration, source overlap
does not double count events, and log rotation/session changes are handled.
Estimates remain labeled. Group metrics and other unproven sources remain deferred.

## Nearby-monster and automatic-combat track (in progress)

December 10 transport follow-up: desktop-key testing did not establish cast
acceptance. The user requested and authorized a native activation bridge. Rust
host/DLL transport, bounded IPC, exact loaded-code checks, isolated fixture
dispatch/cancellation/teardown, and live read-only main-thread/boundary observation
now pass. Live native slot 2/3 release/cooldown confirmation, repeated slot 2
cycles and automatic target acquisition passed in the bounded experimental path.
The complete event lifetime/release contract remains unproven; ordinary
activation remains disabled. The user approved a bounded session-only native
experiment and automatic selection of a
hostile NPC in range. That path requires one pending action, target/release/
cooldown confirmation and immediate fault suppression. The later explicit user
follow-up removes the eight-attempt cap: the session toggle may continue without
a count or duration limit. The next follow-up retains the on setting through
recoverable guards, cooling down and revalidating fresh state before automatic
rearming. The next follow-up authorizes automatic reconciliation of uncertain
native outcomes: prove previous-host retirement, a new top-level game-thread
boundary, both inputs released, empty queue, gameplay validity and enabled-slot
readiness before fresh rearming. Recovery is read-only, retains unknown proof,
waits at least one second between attempts and never replays an old intent.
Dispatch expiry and acknowledgement waits are separate. Stop always cancels
automatic rearming. See
[native activation research](docs/combat-native-activation.md). No live native
call is accepted by an address or vtable discovery alone.

The user selected automatic attack, block, dodge and ability inputs driven by
nearby monsters and game state. SPEC.md defines the observation, range, rules,
intent and execution contracts. This track takes priority over selecting other
optional combat analytics, without asserting that existing release/live gates
are complete. The initial specification-only stop was superseded by the user's
full-workflow/local-deployment request and explicit 2/3 ability test. C0-C4 retain
their evidence gates. Local test installation does not complete C4 or authorize
publication; unsupported actions remain disabled. The normal Combat surface now
exposes an explicit session-only automatic-combat toggle, Stop, ability and
auto-target controls without requiring a special launcher. Startup stays off;
per-action deadlines, release/cooldown checks and uncertain-result holds remain.
Requested-on intent survives temporary interruptions within the running session;
no intent is restored automatically at application startup. ABI3 now distinguishes
proven no-invocation native preflight guards from uncertain results; local live
validation confirmed both slots, automatic acquisition and preflight recovery.
The later background request removes desktop focus as a gate only for explicitly
enabled native experimental combat (ABI4); process/window binding and all other
gameplay/release/cooldown checks remain. Broker and desktop-input focus guards are
unchanged. Complete lifetime, long-session and native Windows acceptance remain open.

The December 11 follow-up adds native activity maintenance to the enabled combat
session. Trace the normal activity handler and AFK transition independently of
ability dispatch, validate its exact route/binding and cancellation in isolation,
then verify idle resets and the normal Away-clear transition live. A periodic
native MouseX impulse shares the executor and preserves gameplay guards, source
capture expiry and explicit Stop; raw timer/flag writes remain prohibited. Local
installation now requires the matching ABI6 host/DLL pair. Long-session and physical
Windows acceptance remain separate gates.

The next follow-up repairs target-selection confirmation recovery. Extend the
shared read-only capture with explicit empty/selected/unknown target state,
recheck its lifetime/ownership after capture, and reconcile only acknowledged
completed target events from newer coherent observations. Regression checks must
cover the lost-selection timeout, delayed expected target, changed/manual target,
unknown/stale data, automatic fresh rearming and Stop, while unconfirmed casts,
releases and transport continue to latch. Install the tested companion locally;
no native protocol/helper change is needed.

The next scan follow-up replaces the fixed four nearest relationship queries
with a sixteen-query living-NPC budget and fair rotation. Prove coverage beyond
the old prefix, priority for selected/in-range NPCs, movement/list churn and
owner/world resets using synthetic observations, then measure live capture cost
without raising existing deadlines. Query outcomes remain fresh per-field facts;
cursor state never grants action permission. Loop locally through acquisition,
casts and recoverable guards, addressing demonstrated failures within the
existing native contracts before handback.

### C0: Field feasibility and evidence contracts

Inventory the exact-build current-world actor source, lifetime identity,
hostility/classification, current target and player gameplay/input-context fields.
Separate mandatory observation fields from optional health, combat cues,
cooldowns and action eligibility. Define supported coordinate units/frames and
range policies. Establish numeric scan, capture/skew, freshness, reaction,
stop/release and overhead budgets before acceptance measurements. The existing
250 ms reader and one-shot Broker input are starting points, not proven backends.

Exit: reviewed sanitized evidence describes each field and its transitions,
including unsupported fields. Read-only live experiments, when authorized, must
distinguish friendly/hostile NPCs, pets, props and dead/despawned actors across
target changes, address reuse, loading and restart. Define versioned observation
and intent contracts and synthetic fixtures before assigning dependent work.
Missing evidence blocks its dependent feature, not independent observation work.

### C1: Bounded monster observations and range

Integrate monster discovery through the existing single session worker with
per-field age/validity, lifetime keys, coverage and cancellation. Add the Combat
Observe surface, configurable proximity radius and independently gated action
range. Optional map markers reuse proven map context; map import is not a
prerequisite for independent world-space proximity. Keep historical spawn caches
separate and keep combat inputs disabled.

Exit: synthetic bounds/corruption, identity reuse, partial-scan, mixed-generation
and coordinate/range boundary checks pass. Paired live evidence proves the
displayed monsters and distances on each supported build/platform, including
vertical separation, floors, walls, despawn and zone changes. Incomplete discovery
is visible and cannot prove absence. Record performance against C0 budgets.

### C2: Pure rules and dry run

Implement bounded declarative rules, three-valued predicates, per-action contracts,
deterministic priorities, hysteresis, retrigger intervals and expiring intents.
Expose configuration, proposed action, evidence and suppression/outcome reasons.
Default all rules disabled; no desktop input in this stage.

Exit: replay tests prove unknown/stale data, target switches, incomplete coverage,
simultaneous defense/offense, boundary oscillation and superseded intents cannot
produce invalid actions or repeated backlogs. Review disabled/example rules
against their real field prerequisites. Dry run on authorized paired live
observations meets measured timing budgets; no cast/telegraph is inferred from
sparse resource changes.

### C3: Guarded desktop execution in isolation

Add exclusive input coordination across combat and Broker plus platform adapters
for configured taps, bounded holds and dodge chords. Include foreground/process/
build/context guards, owned-key tracking, independent watchdog/Stop, cancellation,
partial-send cleanup and deliberate rearming. Do not dispatch to the game yet.

Exit: pure guard tests and isolated Linux X11/Windows receiver tests prove each
supported action primitive, physical-key conflict handling, Broker exclusion,
focus changes, blocked-reader behavior, expiry and release on cancellation/fault.
Measure Stop/release latency and establish process-failure cleanup for held
actions. Unsupported backends/actions stay disabled. Complete independent review
before live-input acceptance; existing text hotkey tests are insufficient.

### C4: Bounded live acceptance, then packaging

With separate authorization for live input, use one operator and an explicitly
armed test profile. Prove each configured attack, block, dodge and ability against
the actual target/loadout, range, obstruction, readiness and context contracts.
Exercise manual intervention, chat/menu/Broker, focus loss, emergency Stop,
death/respawn, loading, reconnect, binding/config changes and sustained overhead.

Exit: record OS delivery separately from observed game execution and unknown
outcomes; no runaway repeats, stale-target actions or stuck owned keys. Every
enabled action meets C0 budgets with per-build/backend evidence. Observation can
ship independently if execution remains unsupported, labeled accordingly. Run
relevant full Rust/build/lint/test and packaging gates after implementation;
install, publish or release only when separately authorized. Rollback disables
execution first, releases owned inputs, and retains compatible user configuration
without restoring armed state.

## Validation and rollback throughout

- Record commands, outcomes, fixture versions, environment, and observed limits.
- Use small synthetic or sanitized fixtures instead of process-memory dumps.
- Run relevant checks after changes; retain unchanged passing evidence.
- Keep new readers/features individually disableable.
- Version configuration/history schemas and preserve user data on rollback.
- Version map catalogs/assets/calibrations independently and keep per-area
  acceptance evidence. Never substitute a synthetic marker for live validation.
- Publish releases only when explicitly authorized; a passing CI run is not a
  substitute for live companion-window and memory validation.

The nearby collectible extension is a bounded user-requested observation slice:
prove the blue interaction candidate and its position, show a distinct gated map
marker, and record live acceptance. Broader collectible discovery/persistence
requires separate evidence and is not implied by this prototype.

User expansion: replace the nearby-only layer with an opt-in ground spawn layer.
Enumerate bounded current-world live objects incrementally, refresh candidates,
expose scan progress/limits, and retain stable map geometry. Validate multiple
markers, toggle persistence, freshness and lifecycle rejection before publication.

Exobyte follow-up: use the user-identified nearby resource as evidence for its
exact definition/package pair, extend the existing layer and verify it live.

Spawn stability follow-up: separate last-seen location lifetime from incremental
scan results and player freshness; validate retention and context invalidation.

User refinement: remove a cached location only after two consecutive complete
scans fail to detect it. Partial/interrupted scans do not count; a new detection
resets the miss count. Native worker owns completed-scan evidence in native.rs;
cache worker owns expiry tests and integration.

Map presentation follow-up: prioritize canvas space, move technical evidence
and setup into toggled windows, and verify canvas stability and live rendering.

Pickup cleanup: reject shared effect objects and unproven variants. Re-enable
exo-material only after paired positive/negative evidence proves a specific
identifier; do not extrapolate one nearby interaction to every shared prop.

Current-area repair: validate the observed audio-free alternate Gotham world
against its designer stream, retain conservative rejection elsewhere, and verify
map import plus marker presentation live. Label retained maps honestly on gaps.

Map-view preference follow-up: retain zoom across map loads and automatically
follow the player after successful loads, while ignoring obsolete loader results.

Exo-material refinement: validate the user-confirmed node's owned crafting effect,
add guarded discovery and cache regressions, and verify its map marker live.

### Character On Duty feat follow-up

Rank missions within Solo, Duo, Group and Raid by remaining feat points, with default hiding
of completed entries, source-linked catalog coverage and character-bound Census
completion reads. Lead owns application wiring, lifecycle, integration and checks;
solo_feat_catalog owns sourced catalog; feat_api_research owns bounded completion
client; player_detection_review owns catalog model and view (all gpt-6.1-sol).
Public catalog/ID gaps block an exhaustive acceptance claim. Preserve unknown
status and make unavailable mission catalogs visible while documenting coverage.

### Live feat completion fallback

Use read-only native character-owned feat state and serialized definitions to
resolve catalog entries unavailable through the public definition API. Lead owns
live experiments, native/session integration, view/source separation and gates.
The gpt-6.1-sol exo_effect_reader worker owns the bounded pure codec; the
player_detection_review worker owns the bounded snapshot parser and synthetic
mutation tests. No worker operates the game. User-provided completed/incomplete
examples are the live gate. Unknown/ambiguous definitions and remaining catalog
coverage gaps stay visible; no exhaustive coverage claim follows this phase.

Cache follow-up: player_detection_review owns the bounded session cache and
synthetic reuse/invalidation tests; lead owns native-reader integration, live
cold/warm measurements and final gates. Confirmed completions are monotonic for
the same native owner. No persistent native pointers or cross-character reuse.

Character stability follow-up: lead owns session-retained feat knowledge and view
wiring; gpt-6.1-sol player_detection_review owns consistent faction filtering and
API completion refresh retention. Validate scan gaps, owner resets and live UI.

Remaining-unknown follow-up: gpt-6.1-sol player_detection_review owns bounded exact
match disambiguation and synthetic tests. Lead owns catalog/source reconciliation,
private live validation and integration. Zero unknown for a validated character
does not establish exhaustive catalog coverage or validate other factions/builds.

Ordinary-launch faction follow-up: lead owns saved preference, API-reference
lifecycle, installation and live restart/connection evidence. gpt-6.1-sol
player_detection_review owns explicit faction selection and filtering tests.

## Broker extension (implemented; bounded observations validated)

1. Verify API capabilities and paired native My Wares/search observations.
2. Add bounded snapshot parser and synthetic corruption/mutation coverage.
3. Integrate one worker, session-bound observed-listing cache and Broker tab;
   preserve partial coverage, unknown quantities and observation ages.
4. Validate installed UI, lifecycle isolation, local gates and independent review
   before authorized publication and merge.

Worker assignments: player_detection_review owns the pure native Broker parser;
exo_effect_reader owns offline item-name/ownership research. Both use gpt-6.1-sol,
with no live reads. Lead owns live experiments, shared interfaces, UI integration,
status, commits and acceptance. No worker may spawn another worker.

## Broker Update prices (active)

User selected normal Broker controls instead of injection. Lead owns integration,
UI confirmation, live operator checks and publication. gpt-6.1-sol worker
player_detection_review owns the transport-independent bounded scan queue;
exo_effect_reader owns the X11 input adapter, without live input or reads.
Validate synthetic response correlation/cancellation and desktop context checks,
then a user-triggered live scan of the observed wares before release acceptance.

Transport superseded: user switched to in-process Broker search after UI testing.
Both workers are reassigned to offline ABI/thread/lifecycle and Wine/Rust loading
feasibility research. No injected call or game-memory write is approved as proven
by earlier offset discovery alone. Lead halted the input prototype and owns any
future bounded live validation after the necessary contracts are established.

## Broker price hotkey

Lead owns price choices, UI, lifecycle, documentation, validation and install.
Worker price_hotkey (gpt-6.1-sol) owns only the bounded X11 hotkey/typing backend
and synthetic tests; no live operation. Independent review follows integration.
Acceptance needs unit checks, isolated X11 typing checks, normal-window checks
and a user-observed in-game field test without submitting a listing.

## Broker search/fill revision

Lead owns two-stage UI, fresh token correlation, clipboard, install and live
acceptance. gpt-6.1-sol worker broker_search_keys owns only guarded name/search
and price-only keyboard paths with isolated Xvfb tests. Worker search_fill_review
independently reviews integration read-only. No worker operates the live game.

## Automatic inventory selection

Lead owns live screen probes, integration, state machine, baseline publication and
installation. gpt-6.1-sol broker_selection_research investigated native UI state
offline and found no proven selection field. broker_screen owns bounded OCR only;
automatic_broker_review reviews integration independently. No worker operates
the game. Acceptance includes changing selected items, no previous price reuse,
fresh unfiltered response correlation, input isolation and live field checks.

## October 20 update and on-demand Broker controls

Lead revalidates the exact updated game build and live map data. Worker
universal_broker_hotkey owns Broker/application lifecycle and shortcut transport;
update_review independently reviews the changes. Outside Broker, only shortcut
detection stays active. A press starts bounded OCR/listing reads; completed or
expired work returns idle with a prepared value retained for the next press.
Lead owns integrated checks, local installation, evidence and commits.

## October 22 startup connection

Lead verifies the reported update against the running executable and read-only
field evidence. Worker auto_connect owns automatic startup selection/connection
and lifecycle tests; connection_review reviews independently. Preserve explicit
selection for ambiguity, exact-build native validation and Disconnect cancellation.
Restart recovery remains a separate saved preference. Lead owns local validation,
installation, evidence and commits; no publication is requested.

## Audio-free MMET110 follow-up

Lead adds the independently observed MMET110 world/designer contract and validates
live map import/marker behavior. area_review independently reviews the bounded
fallback and regressions. After checks, bring all completed local branch commits
onto local main as requested; remote publication remains separate.

## Wiki item contribution (2026-10-25)

Add on-demand name capture through the existing exact-build selected-session
reader. Scoped expiring wiki tokens supply only missing equipped IDs. Capture,
preview and send remain explicit; the wiki records client-provided provenance and publishes names
directly after the player sends them. Synthetic reader, lifecycle, transport and D1/browser
checks establish the integration; do not imply general item stat extraction,
universal build support or character ownership verification.

### Wiki token onboarding correction

Remove the independent reference-lookup prerequisite. Auto-load the linked wiki
account after a complete token paste, retain that account target across game
sampling gaps, and gate capture/send on their actual live-memory/preview needs.
Cover the reported token-only path and stale-result rejection with offline UI
state tests before installing and publishing the correction.

## Rich wiki catalog capture (2026-10-26)

Expand exact-build definitions to independently proven descriptions, requirements,
styles and icon references. Decode exact installed game textures; publish PNGs
to wiki R2. Keep per-slot levels/effects/base stats separate from global item
definitions. Loaded catalog mode seeks bounded batches beyond equipped IDs, with
explicit preview/send and partial-art receipts. The wiki creates substantive item
articles and enriches source pages without replacing community edits. Validate
reader mutation/identity guards, complete API/D1/R2/article/editor flow, repeated
item IDs in distinct slots, actual installed icons and live character values.
Lead owns main publication, installation and live acceptance.

## Cross-platform 0.1 packaging

platform_reader owns Windows read-only process/memory, platform_storage owns
portable settings/maps/assets, platform_desktop owns native desktop/Broker guards.
Lead owns dependencies, integration, release packaging/workflows and validation.
Build Linux and Windows candidates, test Linux artifacts and Windows installer,
complete independent review and publish tagged 0.1.0 with AppImage, RPM, EXE
installer and SHA256SUMS. The user explicitly authorized publication on October 26
before their manual Windows game test; track that test as pending after release.

## Wiki token persistence (2026-10-27)

Save and restore the scoped wiki token across restarts on both platforms. Lead
owns UI/startup integration, docs and validation; wiki_token_storage worker owns
the bounded separate credential store. Preserve explicit capture/send and
stale-result rejection. Test restart, replacement, clear and visible failures
with synthetic tokens only. Existing v0.1.0 release assets remain unchanged.

## Automatic missing wiki items (2026-10-27)

User authorizes automatic contributions for observed Census item IDs absent from
the wiki. Lead owns bounded background scheduling, UI pause/status, session/token
guards, integration and local commits. wiki_auto_transport owns missing-only
transport and synthetic lifecycle tests; wiki_auto_contract owns the adjacent wiki
lookup, atomic missing-only publication and server tests. Preserve manual capture,
existing entries and the single read-only game reader. No release or deployment
is included in this source change; both client and wiki server need an update.
