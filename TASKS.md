# Tasks

## Nearby NPC range (2026-12-12)

- [x] Share Max range between Auto Combat, proximity evaluation and the
  roster. Exclude distant actors before sorting and relationship checks.
  Verify the inclusive 3D boundary and out-of-range selection offline.

## Auto Combat skill pacing (2026-12-12)

- [x] Removed the shared 60-second skill interval after disconnects continued.
  Keep ability cooldowns, per-rule timing and the shared command budget.

## Camp progress and idle work (2026-12-12)

- [x] Pause as distance increases, bound stalled retries and require observed
  progress before repeating steps on a capture. Exercise outward, stationary
  and approaching position sequences offline.
- [x] Reuse the worker X11 connection, deduplicate disabled updates and
  sample disk writes for successful movement acknowledgements. Keep physical
  input backoff, emergency Stop and fresh dispatch validation.
- [x] Skip the NPC roster outside the Combat tab when Auto Combat is off.
  Keep current player and dock observations without target or cast evidence.
- [x] Use ABI9 to correct steering from observed displacement. Test small
  steps, bounded starts, inward arcs and overlapping acknowledgements.
  Three Camp-only returns on the same restored test anchor reached 28, 20 and
  10 units with Auto Combat off.
- [ ] Verify actual knockback and obstacle handling separately.

## Independent Camp (2026-12-12)

- [x] Retain pre-delay movement and ABI8 restricted recovery. Use an independent
  250 ms retry for stalled Camp returns and initial Camp-only reconnects.
  Keep the arrival threshold through stalls and preserve native proof backoff.
- [x] Keep the retired helper's permissions across reconnects. ABI8 separates
  restricted recovery from combat readiness after a Camp movement timeout.
  Require host retirement, released inputs, empty queue and fresh gameplay
  in both cases. Keep combat checks across a switch from combat to Camp.
- [x] Place Camp below Auto Combat in the dock and standalone Combat panel.
  Record the current position on enable, retain it across combat changes and
  clear it on Camp Off, Stop or a changed process, character or world.
- [x] Support return movement without combat rules or targeting. Keep the
  native movement checks, input ownership and cancellation.
  Restrict the noncombat Camp helper to activity and movement.
- [x] Exercise the dock switch with synthetic clicks, the return thresholds,
  stale captures, binding changes, permission combinations and emergency Stop.
- [x] Pace Camp steps independently of casts, targeting and anti-away.
  Keep physical input backoff and emergency Stop shared across actions.
- [x] Verify movement in a live supported session using the matching app and
  helper build. Offline checks do not establish navigation around obstacles.

## Independent anti-away and command pacing (2026-12-12)

- [x] Request anti-away on ordinary startup and when Auto Combat switches off.
  Restrict the helper to activity and observation, keep Broker available between
  events and require fresh gameplay after mode changes. Stop cancels both modes.
- [x] Share one attempt budget across activity, targeting and casts.
  Log native acknowledgements and guards separately. Physical conflicts defer
  all new commands. Cancellation and confirmation stay responsive.
- [x] Cover mode switches, emergency cancellation, user reset, restricted helper
  flags, activity-only recovery and pacing with synthetic checks.
- [ ] Live validation requires the updated app, host and DLL together. Verify
  activity-only operation, combat on/off and Stop. No server rate limit or
  prevention of the previous kick has been established.

## Stopped helpers and disconnect evidence (2026-12-12)

- [x] Reject reuse after Stop, drain late replies, retain pending confirmations
  and route revoked helpers through existing recovery checks. Delayed successful
  and guarded activity replies passed 12 consecutive offline runs.
- [x] Record fresh disconnect codes alongside the combat timeline. Offline
  fixtures cover stale, partial, invalid, repeated and replaced records.
- [x] Captured <0x0006,33,0> before shutdown replaced it with <0x0001,0,0>.
  No recurring helper permission failure or immediate command burst preceded
  the kick. The server-side reason remains unknown.

## Automatic executor reconciliation (2026-12-11, locally validated)

- Fix activity deadline/acknowledgement races and safely reconcile uncertain
  execution without replaying old intents. ABI 6 exposes native host identity;
  read-only recovery proves its retirement, a top-level game-thread boundary,
  released inputs, empty queue and fresh enabled-slot readiness before rearming.
- Lead owns protocol, host/hook, client/runtime, integration, build/deployment,
  live operation and commits. One live operator only.
- Worker `native_recovery_plan`, `gpt-6.1-sol`: owns only new
  `src/native_recovery.rs`, bounded read-only verifier and synthetic tests.
  Interface: `verify(base, &GameContext, &[Slot], read) -> Result<(), String>`.
  Stop after tests/report; no live operations, Git or nested delegation.
- Worker `recovery_fixture`, `gpt-6.1-sol`: owns only
  `native-bridge/src/bin/fixture.rs` and `scripts/check_native_bridge.py`.
  Add isolated recovery/delayed-activity cases with unchanged original-call
  counters during recovery. Shared protocol/export changes go through lead.
  Stop after fixture validation/report; no live operations, Git or delegation.
- Worker `runtime_reconciliation`, `gpt-6.1-sol`: owns only
  `src/combat_input.rs`, automatic recovery ticket/backoff and runtime tests.
  Lead supplies `Client::host_identity()` and read-only
  `Client::recover(binding, retired, slots, cancelled)` with the existing
  `NativeActionResult` result type. No live operations, Git or delegation.
- Worker `native_recovery_plan` follows with a read-only review of the complete
  integration, especially callback retirement, late replies and UI rearming.
  Findings only; lead fixes shared code and owns final acceptance.
- Implementation, independent integration review and regression checks passed:
  464 workspace tests, 292 headless tests, strict Linux/Windows GNU Clippy,
  optimized native/application builds, 12 installer tests and 26 isolated cases.
- First live helper interruption preserved the recovery ticket and caught an
  aggregate read-budget issue. Removing duplicate event-plan traversal preserved
  all guards/budgets; automatic reconciliation then resumed confirmed slot 2/3
  casts. Final optimized app and ABI6 helpers are installed locally and running.
- Final installed-build watch passed for 360.17 seconds: 109 additional confirmed
  casts (84 slot 2, 25 slot 3), 30 target confirmations and 12 activity events.
  The complete installed run ended that watch at 123 casts (95/28), 35 target
  confirmations and 14 activity events. No hard holds occurred.
- Terminating only the owned native helper twice triggered automatic executor
  retirement/reconciliation and resumed both abilities, without app/game restart
  or toggling combat. The second recovery waited through nine not-ready proofs
  before cooldowns cleared. Known target/pointer preflight guards also recovered.
- The installed app matches the validated release binary. The companion remains
  running with session combat on; startup permission is still never persisted.
  Production event lifetime and physical Windows acceptance remain open.

## Current status

Phase 0 acceptance remains open. The managed companion displays exact API
references plus build-gated experimental native resources, position and streaming
area. Automatic local-only import covers all 313 installed main map overviews,
with background loading on fresh area changes and reusable private caching.
The user confirmed matching map/marker movement in Gotham and MHDT0107.
Quantitative accuracy, other indoor routes/floors, multi-launch profile and full
desktop acceptance remain pending. No phase is declared complete.
See [live map evidence](docs/live-map-preview.md). PR #1 through PR #3 are merged. The completed offline
slice added optional restart recovery, API cache/backoff, cancellable imports, per-map
calibration evidence, preference reset, and user-local install/rollback. See
[offline hardening evidence](docs/offline-hardening.md).

December 10 next feature direction: nearby-monster observation, range evaluation
and configurable automatic attack/block/dodge/ability inputs. Specification and
implementation work is recorded below. Observation and rule evaluation exist;
automatic cast acceptance remains open. Existing releases and phase acceptance
status remain unchanged.

## Planning

- [x] Inspect the existing API contract and cache behavior.
- [x] Review DCUO-Assistant for feature inspiration.
- [x] Document scope, source limitations, architecture, and phased acceptance criteria.
- [x] Specify the managed X11 companion-window contract and two-monitor acceptance checks.
- [x] Define application shell, current-character workflow, and Map-tab requirements.
- [x] Include both open-world and indoor/instance maps in first-release scope.
- [x] Define explicit `gpt-6.1-sol` worker assignments, ownership, and integration gates.
- [x] Specify nearby monsters, action range and configurable automatic combat inputs.
- [ ] Resolve remaining desktop/launcher details and initial feature priorities.
- [ ] Select a project license before application code is distributed.

## Worker coordination

### Full combat implementation and local test deployment (2026-12-10, active)

The user now requests implementing the full monster-reading and automatic-combat
workflow before local deployment. This supersedes the specification-only stop
below. Local build/install/launch is authorized; publication remains separate.
Readers remain read-only; do not send experimental game inputs without the
required proven field/input contracts. Incomplete capability must stay visible.

Shared architecture: one session reader publishes generation-bound combat
snapshots; pure evaluation returns expiring intents; one guarded input owner
arbitrates combat and Broker. Lead owns native/session/application integration,
shared wiring/settings, live observation, final checks, documentation and Git.

- `combat_fields` (gpt-6.1-sol): offline read-only research of native reflection,
  installed build metadata and existing bounded reader interfaces. No owned files.
  Return candidate actor/lifetime/target/hostility/context fields with provenance,
  concrete bounded discovery steps and unresolved contracts. No live game reads,
  inputs, asset copies in Git, edits, Git operations or nested delegation. Stop
  at report; lead is the only live operator.
- `combat_rules` (gpt-6.1-sol): owns new src/combat.rs only, no manifests/wiring.
  Implement bounded pure observation/range/config/rule/intent types and evaluator
  against the SPEC contract, with synthetic tests and supplied-clock semantics.
  Mandatory shared names: Snapshot, Entity, EntityKey, Config, Rule, Action,
  ActionKind, Intent, Evaluation and Evaluator. Optional/unproven evidence must
  suppress dependent actions. Snapshot binds process/build/session/world/owner,
  capture interval and per-field validity; intent retains dependencies/expiry.
  Send public interface sketch to lead before filling implementation. No desktop,
  live reads, settings/application/native edits, Git or nested delegation. Stop
  at tested module and report; lead reviews interfaces before integration.
- `combat_input` (gpt-6.1-sol): owns new src/combat_input.rs and new
  src/combat_input_linux.rs / src/combat_input_windows.rs only. Prerequisite:
  approved src/combat.rs public contracts. Implement exclusive RAII input leases
  (Broker/Combat), foreground process guards, bounded input primitives and a
  watchdog runtime receiving fresh configuration/snapshot/intent updates, explicit
  foreground hotkey arming, Stop and fault cleanup. No live-game inputs; use
  synthetic/isolated receiver tests only. Lead owns Broker integration, module
  wiring and UI. Stop at tested backend with honest capability limitations; no
  Git operations or nested delegation.

Follow-up `combat_fields` owns new src/combat_memory.rs only after its offline
research report. Implement a bounded pure current-world PawnList snapshot parser
against lead-proven reflection layout and class/schema callbacks; return raw
NPC/health/position/target-candidate observations with explicit unknown hostility
and eligibility. Synthetic corrupt/partial/mutation tests required. No native,
session, module wiring, live operations, Git or nested workers. Lead supplies
read-only callbacks and validates every reflected class before decoding it.

Further `combat_fields` follow-up owns new src/combat_relationship.rs: implement
the exact-build restricted native hostility branch established by offline
disassembly, with bounded indexed-tree reads and revalidation of every dependency.
Reject unsupported components/contexts rather than approximating relationships.
Use synthetic fixtures; lead alone performs paired live reads and integration.

Follow-up `combat_rules` owns new src/combat_view.rs plus its existing combat.rs
only: responsive Combat Observe/Dry-run/configuration/status surface against the
approved Config/Snapshot/Evaluator and input Runtime APIs. No application/settings
or module wiring edits. Lead integrates saving, reader enabling and Broker input
ownership. Synthetic UI tests only; no live operations, Git or nested workers.

`combat_spec_review` (gpt-6.1-sol) returns for read-only integration review of
the current combat modules, native/session bridge, settings and Broker ownership.
No owned files or live operations. Report concrete correctness/acceptance gaps;
lead fixes findings and retains all unresolved live/action gates. No Git or
nested delegation; stop at review report.

Additional read-only `combat_spec_review` research examines native input-context
gates (chat/menu/gameplay) and player-input/ability readiness expressions in the
installed exact build. No live reads, inputs or owned files. Return bounded
read-only decoder contracts only when established from metadata/code evidence.

`combat_input` follow-up owns new src/combat_abilities.rs only: bounded pure
read-only capture of the two user-confirmed tray abilities, loaded definitions,
cooldown/resource/range facts and input-context observations. Shared output is
raw proven facts, never permission to dispatch. Reject alternate/shared/unknown
contexts. Lead supplies reflected schema checks, configuration/action proof wiring
and paired live validation. Synthetic mutation/bounds/cooldown tests required;
no live reads, game inputs, Git, shared wiring edits or nested workers.

`combat_fields` follow-up owns new src/combat_dispatch.rs only: bounded per-press
revalidation of selected process/pawn/target identity, chat/menu context, native
hostility/targetability, exact 2/3 bindings, cooldown/resources and geometric range
through the shared read-only memory interface. No second background sampler.
Lead owns Binding/EntityKey lifetime fields and backend wiring. Synthetic guard
tests; no live reads/inputs, Git, existing-file edits or nested workers.

User supplied Paradox Reaper and requested ability key 2 Birds' Blitz and key 3
Gravity Well whenever off cooldown. Paired user chat observations established
the native chat gate changes 0 -> 1 -> 0 while uiMode remains GAME; both gates
are required. Live loaded definitions independently matched both exact slot
names and 2500 game-unit declared range. No cast acceptance is claimed yet.

Provisional C0 limits for this cooldown-driven ability slice, before acceptance:
capture deadline/skew 200 ms, field/snapshot age 500 ms, intent TTL 100 ms, one
pending/active action, Stop reaction target 100 ms for supported tap primitives.
These do not establish suitability for reactive block/dodge cues or holds.

Implemented the selected two-ability workflow: one bounded NPC sampler,
independently decoded native hostility/targetability, exact loaded tray names,
normal cooldown/resource facts, typed rules, separate dry-run/execution epochs,
guarded paired taps and Combat UI. Binding includes pawn and context generation;
target keys include native 64-bit ID, object-table index and actor address.
Addresses remain internal. The `--combat` local test starts observation with the
requested rules prepared and all input disarmed. Generic attack, block, dodge,
other loadouts and passive line of sight remain unsupported.

The per-press guard rereads actual bindings, player/target identity and positive
health, relationships, costs/cooldowns, chat/menu/locks and 3D distance. A mailbox
authorization epoch cancels a dispatch when selection/configuration changes
during revalidation. Local Combat stop leaves Broker work alone; Emergency Stop
cancels both. Per-press read-only validation passed against an eligible live
hostile target in 29 ms without input. The user's manual test changed both native
activation timestamps; Gravity Well was observed cooling and returning to ready.
Birds' Blitz's shorter countdown ended before the capture window, so a complete
countdown is not claimed. No automated live casts have been sent during development.

Independent review found dry-run trigger consumption, tap-duration ambiguity,
in-flight authorization invalidation, fresh-health and unsupported-predicate
gaps. Lead corrected these with separate execution state, explicit instantaneous
taps, an atomic epoch checked before pressing, fresh health and a TargetHostile
restriction for this profile. Relevant regression checks pass.

Validation before installation: workspace and headless Rust checks, strict Linux
and Windows all-target Clippy, isolated Xvfb keyboard/mouse pairs, 58 combat tests
under a fresh private Wine desktop, release build and all 12 installer tests.
Managed X11 startup/relaunch passed. Final counts/install evidence are recorded
after the local deployment below. Windows native game and full combat C4
acceptance remain open; no publication is authorized by this task.

Local test deployment completed. Core commit: 28bfd1c. The release binary was
installed with the ownership-aware local upgrader and verified byte-for-byte
(SHA-256 71c52027c3009dc4f09ad49c799cb5aa5ec46c741b6735c9b4c6662e0d253745).
The old companion closed through its WM_DELETE_WINDOW protocol; DWM did not
honor the generic close request. Existing preferences were preserved, a private
pre-combat backup was created, and imported maps/token storage were untouched.
The installed app is running with --combat, the two requested rules prepared,
and input initially disarmed. Its visible window has the exact stable class,
normal type and override_redirect=false after startup. The first attribute
query raced initialization; the settled properties passed validation.

Final validation: 378 workspace tests passed / 7 opt-in ignored, 249 headless
tests passed, strict all-target Clippy passed on Linux and Windows GNU, formatting
and diff checks passed, debug/workspace and release builds passed, isolated Linux
tap tests passed (8), and 58 combat tests passed in isolated Wine including the
Windows keyboard/mouse receiver. All 12 installer tests and two managed X11
startup/relaunch checks passed. The final read-only dispatch check passed in
29 ms. No automated gameplay input was sent by the lead. Actual armed cast/hit
acceptance is the user's local test; held/generic combat and native Windows
live-game acceptance remain incomplete. Published releases are unchanged.

Local-test repair follow-up: the saved enabled 2/3 rules were correct, but the
live name table had 247,905 populated entries and 256,087 reserved slots. The old
250,000 capacity bound prevented reader attachment. Reader attachment, refresh
and per-press validation now share bounded name-header validation, with unchanged
individual-read, time, anchor and ownership checks. Startup auto-connect also
kept generation zero, which combat rejects; production now starts at generation
one, matching the prior offline fixture. A real-constructor regression covers it.

The worker now skips consumed requests before checking intent expiry, so an
already delivered/failed request cannot stop observation on a later watchdog
tick. Known native range exits rearm a ready cycle; unknown range still blocks.
Regression tests cover expiry, malformed/grown name headers and native range.

The authorized live test exposed a desktop shortcut error: Ctrl+Alt+F8 invoked
Linux virtual-console switching. Restored the graphical session on tty7. The
game and companion exited during that event; no successful cast evidence came
from it. The user clarified that Ctrl+Shift is allowed and Ctrl+Alt hotkeys are
forbidden. Combat now uses Ctrl+Shift+F8/F9, rejects Alt, and requires release.
The new shortcuts and input pairs passed on a private Xvfb display. Optional
DCUO_COMBAT_TRACE=1 logs input-state transitions for local loop diagnosis.

The subsequent physical shortcut watch proved Ctrl+Shift+F8 reaches X11 and
arms the worker. Fresh dispatch then blocked because Num Lock was enabled.
Combat now permits the already tested independent Num Lock mapping for top-row
digits, while rejecting shared/unknown mappings, Caps Lock and held modifiers.
The Broker shortcut is migrated to Ctrl+Shift+P on Linux and Windows to honor
the user's prohibition of Ctrl+Alt hotkeys throughout the application.

Further live traces found that the observation profile changed when an ability
cache entry was temporarily missing. The profile now identifies the exact-build
decoder consistently; each missing action field still blocks dispatch. Initial
arming proves the current player/input context and exact action binding, then
can wait for a target. All cast requests still need fresh target, relationship,
range, cooldown, resource and binding proofs. Ordinary action/target gaps do not
revoke an idle arm. A missing capture clears intents and cancels in-flight
dispatch; an already armed loop may wait only until the last valid capture's
fixed expiry. Stop, focus/process/config/session changes and known bad gameplay
still stop it. Initial arming waits within its original two-second request
deadline for fresh proof instead of failing on a single capture gap at release.

Unrelated object-table appends now make the census partial when the table base
and independently checked slots remain stable. Replacement, shrinkage and
invalid bounds still fail. No scan or per-read budget was expanded.

Repair validation: 383 workspace tests passed / 8 ignored, 252 headless tests
passed, 11 opted-in input tests passed on private Xvfb, strict Linux/Windows
all-target Clippy and release build passed.
The corrected local installation matches the release binary byte-for-byte.
Live cooldown-cycle acceptance was rechecked after the game restart. Multiple
bounded attempts found missing targets/captures; one earlier tap reached OS
delivery, but no automatic activation/cooldown cycle was established. The reader
and arming repairs are not evidence of successful casting.

The user then requested another way to activate abilities instead of broadcasting
keys. All desktop tests stopped, the test-owned held key was released, and the
companion was closed. Read-only reflection plus offline disassembly identified
the original SuperpowerTwo/Three Down/Up events, input enums 21/22, zero external
parameters and the reflected event dispatcher. No native call or code loading
was performed. There is no existing ability IPC/bridge; safe game-thread,
lifetime, release timing, request cancellation and helper teardown remain open.
See [native activation research](docs/combat-native-activation.md). Published
releases remain unchanged.

Latest repair checks: 390 workspace tests passed / 9 opt-in ignored, 255 headless
tests passed, strict Linux/Windows all-target Clippy passed, and the release build
passed. The private Xvfb input tests passed before key-based testing stopped.
Local commits d4041a4 and 6aa63c9 record reader/startup and Broker shortcut repairs.

### Native bridge implementation and local validation (2026-12-10)

The user approved the in-process bridge and isolated loading/thread tests before
any live ability call. The Rust workspace now contains a Windows hook DLL,
owned host process and synthetic fixture, with a bounded shared mailbox, absolute
deadlines, cancellation epochs, replay rejection, host/process lifetime checks,
loaded-code verification and drain/unhook cleanup. Existing game readers remain
read-only. Production combat desktop tap delivery was removed; Ctrl+Shift arm/stop
polling remains, and Ctrl+Alt is never used.

Worker ownership: `native_host_fixture` implemented host/fixture and PE verifier;
`activation_transport_research` implemented DLL transport and reviewed transport
integration; `combat_loop_review` implemented pure exact-build call contracts and
reviewed event lifetime/release behavior. Lead owns shared interfaces, companion
integration, live operations, documentation, deployment and commits. Workers used
synthetic/offline evidence only and did not create readers/game sessions.

Four isolated Wine cases passed, including balanced events for both slots,
nested-boundary cancellation, a valid deferred request expiring at its original
absolute deadline, disabled casting, replay rejection and fresh casts rejected
after Stop. The optimized DLL then loaded in the actual selected game. Four
read-only observations matched the stored main-loop thread, top-level stack and
VM depth zero; exact loaded executable code matched its build. Host shutdown
returned success. The debug helper had first rejected its code-verification time
budget; optimized helpers passed. Gamescope outer/inner window selection was
corrected while retaining the outer desktop focus guard.

Live activation is intentionally blocked: `PAIR_LIFETIME_PROVEN=false` is enforced
in the UI, runtime and DLL. Down can invoke callbacks; fresh release resolution
can fail after Down, and cached release pointers lack a proven lifetime contract.
TAP and RELEASE-only alternatives do not establish a safe one-shot. No live
ability event was invoked. Full live dispatch/target validation and native
activation/cooldown-cycle acceptance remain open. See
[native bridge evidence and reproduction](docs/combat-native-activation.md).

Native bridge validation: 411 workspace tests passed / 10 opted-in tests ignored,
262 headless tests passed, strict Linux and Windows GNU all-target Clippy passed,
format/diff checks and optimized companion/helpers built. Four private Wine
fixture cases passed; the explicitly selected live companion-client observation
test separately passed with permission off and no combat intent. Five synthetic
Xauthority tests cover peer/display selection, truncation, ambiguity and bounds.
Core bridge commit: c268895.

The optimized native host/DLL were installed under the user-local libexec path;
the fixture was excluded. The updated companion was installed with the existing
ownership-aware upgrader and verified byte-for-byte, then launched with --combat.
Its settled X11 window has the stable companion class, normal managed type and
override_redirect=false. Execution permission is disabled and its reason is
shown in Combat; observation remains available. Native helper packaging/rollback,
native Windows desktop acceptance and live automatic casts remain incomplete.
An isolated five-second Combat UI smoke test rendered the disabled permission
and explicit blocker, then exited normally without inputs. The live managed
window is on the game monitor and can be obscured by the fullscreen game.

### Fair living-NPC relationship coverage (2026-12-11, installed and live validated)

User requests looping and fixing the remaining scan starvation. Read-only
diagnosis proved that friendly/dead nearby actors consumed the four fixed
relationship slots while additional living, targetable hostiles in ability
range remained unknown. Lead owns the reader integration, module wiring,
status/probe diagnostics, checks, commits, local installation and live loop.
Observation stays read-only; no native protocol or execution-guard changes.

Shared interface: new combat_scan module exposes Candidate { key, distance,
npc, alive, selected }, Scope { world, pawn, owner }, Scheduler::default(),
Scheduler::choose(scope, max_range: Option<f64>, &[Candidate]) ->
Result<Vec<EntityKey>, String>, and MAX_RELATIONSHIP_CHECKS = 16. Keep only
cursor/scope state, never cached hostility or permissions. Reserve a living
selected NPC and nearest in-range living NPC, then rotate fairly by stable
entity key through remaining in-range NPCs; use spare slots outside range.
Unknown range uses all living NPCs as the ordering pool, never an action proof.
NPC motion/list reordering must not reset fairness. Context changes reset it.
Preserve the existing 200 ms and read/byte limits; unqueried/failed fields remain
unknown and all target/cast/release/cancellation guards remain in force.

Worker fair_relationship_scheduler (gpt-6.1-sol) owns only new
src/combat_scan.rs and synthetic tests. Prove fixed budget, exclusion of corpses
and non-NPCs, selected/nearest priority, full rotation beyond sixteen candidates,
stable ordering/motion, dynamic removals/replacements, context reset and invalid
inputs. No shared-file edits, live operations, Git or nested agents. Stop at
tested scheduler/report. Lead supplies module declaration and integrates reads.

Worker fair_scan_review (gpt-6.1-sol) independently reviews the completed
scheduler/reader integration, read-only. Focus on starvation, dynamic ordering,
identity reuse, per-field unknowns, bounded cost and preserving execution guards.
No edits, live operations, Git or nested work; stop with actionable findings.

Scheduler and reader integration are implemented. Six synthetic tests exercise
200-candidate rotation under motion/reordering, fixed budget, living selection,
range priority, dynamic identity replacement/removal, context reset and invalid
inputs. All 454 workspace tests (12 opt-in ignored), 287 headless tests and
strict Linux/Windows GNU Clippy pass; optimized companion/probe build passes.
Independent fair_scan_review found no actionable correctness issue and required
live cost/coverage validation before acceptance. An initial twelve-sample
read-only probe produced eleven combat captures with median 94 ms/max 101 ms,
checking 14-15 living NPCs and finding 7-8 native hostiles without increasing the
200 ms/2 MB limits. One initial cold-cache sample hit the existing budget; a
transient ability-source change remained unknown. A separate bounded read-only
check confirmed fresh hostility beyond the old four-candidate prefix. Native
ABI/protocol/guards are unchanged; prior isolated bridge evidence is reused.
Local installation and live acquisition/casting loop are next.

Committed the implementation as 6924c49. Upgraded the owned local companion
byte-for-byte, closed the prior enabled instance normally and restarted the
tested build with session combat enabled against the same game process. Native
helpers/protocol were unchanged. All twelve local-installer checks passed.

The bounded live watch ran 308.83 seconds after its initial baseline and reached
75 release/cooldown-confirmed casts (60 slot 2, 15 slot 3), 23 confirmed target
acquisitions and twelve native activity events with zero hard holds or process
exits. Eight confirmed acquisitions came from capture ranks four through six,
which the old four-slot prefix could not check; subsequent guarded casts
continued. Known pre-dispatch gameplay/target changes cooled down and resumed.
The normal companion remains running and enabled; no user relaunch is needed.
This closes the observed scan-starvation repair, not general combat, physical
Windows or long-session acceptance. Unconfirmed casts/releases still hold.

### Target-selection confirmation recovery (2026-12-11, installed and live validated)

User requests fixing the target-confirmation timeout that stopped the installed
loop after 62 confirmed casts, and local installation/relaunch guidance. Lead
owns the shared observation contract, runtime/recovery tests, integration,
documentation, local commits, installation and live operation. Do not weaken
unknown native delivery or ability release/cooldown holds. Only a validated
Completed target-selection acknowledgement creates a recoverable target watch.

Shared interface: Player.target_state is Option<Field<Option<EntityKey>>>;
outer None means unknown, a fresh field with None proves no selected target,
and a fresh field with Some(key) proves that selected lifetime. Existing
current_target remains the captured entity used by cast planning. Replan only
after a newer coherent capture, retain fresh-target and in-process guards, keep
one pending action, and cancel recovery on Off/Stop. No native ABI change.

Worker target_state_reader (gpt-6.1-sol) owns only src/native.rs. Populate the
new field from bounded, schema-validated coherent target reads, preserving
unknown/missing versus known-empty and selected distinctions. Recheck selection
and ownership through final capture; do not infer empty from absent actor records.
Add focused synthetic coverage for unknown/empty/selected/change where practical.
No shared module edits, live operations, Git or nested workers. Stop at tested
decoder/report; lead alone installs and tests the game.

Worker target_recovery_review (gpt-6.1-sol) independently reviews the completed
runtime/target-state diff and regression coverage, read-only. Focus on completed
acknowledgement versus unknown delivery, stale/unknown/empty distinctions,
deadline preservation, owner/session changes, Stop and unchanged ability holds.
No edits, live operations, Git or nested work; stop with actionable findings.

Implemented the explicit target-state capture and completed-only reconciliation.
Target timeouts no longer become hard holds: fresh expected targets confirm,
changed targets are preserved through cooldown, and a capture begun after the
original deadline can prove an empty slot for replanning. Missing/stale facts
never prove empty. Context interruptions drop only acknowledged target watches
and require fresh rearming; unconfirmed ability/transport results still latch.
Native execution-time target guards, one pending action and Stop epochs remain.

Regression checks cover lost target confirmation, late expected targets, manual
target changes, unknown/stale/inconsistent states, original-deadline captures,
ability/transport holds, explicit empty-slot planning, final read coherence and
UI automatic rearm/Stop. All 448 workspace tests (12 opt-in ignored), 281
headless tests, strict Linux/Windows GNU Clippy and optimized companion/probe
build pass. Independent target_recovery_review found no actionable issues;
worker-to-UI behavior is covered in separate synthetic pieces, with installed
live validation next. Prior ABI5 fixture evidence applies unchanged to the
unmodified native transport/protocol/helpers. Installation and live acceptance
are pending; published packages are unchanged.

Committed the repair as 9283e8c, upgraded the owned local executable
byte-for-byte and closed/restarted the previous held companion normally. The
same game process and unchanged ABI5 helper pair remained running. No user
relaunch is needed; the restarted companion is enabled. All 12 local-installer
tests passed. The initial read-only probe confirmed the new coherent selected
state and ordinary transient readiness/range inhibition.

The bounded live watch reached 65 release/cooldown-confirmed casts (52 slot 2,
13 slot 3), 21 confirmed hostile selections and eight activity events with zero
hard holds. The exact target-confirmation timeout reproduced naturally: a
newer empty-slot capture entered CoolingDown, automatic fresh rearming acquired
a target again and casts resumed without reset. A subsequent full-run inspection
recorded 24 further confirmed casts after that recovery (18 slot 2, six slot 3)
and eight further target confirmations, still without a hard hold. Temporary
preflight gameplay guards also recovered. This proves the repaired live path;
general ability-pair lifetime, physical Windows and long-session acceptance
remain separate. No desktop keys, game patches or helper ABI changes were used.

### Native activity maintenance (2026-12-11, implemented and locally validated)

User requests continuing until AFK prevention is implemented. Lead owns shared
contracts, implementation/integration, isolated and live validation, local
installation and commits. Native activity must use a proven original game path;
observation readers stay read-only and desktop broadcasts remain prohibited.

Worker native_activity_research (gpt-6.1-sol) owns offline read-only executable
and existing-metadata research, with private findings only in
local-data/combat-research/afk-activity-offline.md. Identify the normal activity
routine, arguments, ownership/thread/lifetime evidence and remaining gates.
No live game/desktop operations, implementation edits, Git or nested workers;
stop at the evidence report. Lead provides bounded live symbol observations.
Implementation waits for a supported contract, followed by synthetic rejection,
cancellation and isolated event tests before a live call. AFK prevention is not
yet installed or demonstrated.

Shared contract: use the exact-build PlayerManagerInteraction InputAxis with the
current local controller ID, original MouseX FName, delta 0.25, delta time 1/60
and gamepad false. Validate the current MouseX binding before dispatch; do not
use a rejected input-device ID or write the idle counter/AFK latch. One activity
request shares the existing executor, deadline and cancellation channel; send
only while session combat is armed, with fresh gameplay and no pending combat
confirmation. A successful native call must reset the observed idle counter.
Activity uncertainty latches a hold and Off/Stop revoke activity permission.

Worker native_activity_plan (gpt-6.1-sol) owns only new src/native_activity.rs,
a sealed read-only exact-build plan and synthetic tests. Lead adds the parent
module declaration and owns protocol/hook/runtime integration. Require current
owner/world, local player, PlayerManagerInteraction membership/class/vtable,
MouseX binding and gameplay guards; preserve bounded reads and stable rereads.
No live operations, shared-file edits, Git or nested work. Stop at tested plan
and report any missing caller evidence before recommending a live call.

Worker native_activity_fixture (gpt-6.1-sol) owns only
native-bridge/src/bin/fixture.rs and scripts/check_native_bridge.py. Extend the
owned fixture/harness to ABI5 Activity/CheckActivity, separate activity counts,
the exact Windows axis ABI, permission/background rejection, no-event checks,
replay, expiry, Stop and uncertain postcondition coverage. Lead owns build.rs
exports and hook calls. Tests use a private Xvfb/Wine fixture only; no game or
user desktop operations, shared-file edits, Git or nested work. Stop with
isolated evidence and remaining blockers; lead runs integrated validation.

Worker native_activity_review (gpt-6.1-sol) performs an independent read-only
review of the final activity diff, focusing on permission scope, full route
identity, freshness, Stop/cancellation, no held input, uncertainty latching and
the runtime schedule. No edits, live operations, Git or nested work. Stop with
actionable findings and validation gaps; lead resolves findings before install.

Implemented ABI5 Activity/CheckActivity and explicit experimental activity
permission. One original MouseX impulse (0.25, delta time 1/60, real local
controller, keyboard/mouse source) requires the exact supported command,
interaction array, native dispatch route, owner/world and gameplay context.
It has no held input or release phase. Same-callback consumed return and idle
reset are required; uncertain delivery/postconditions hold execution. Runtime
waits for pending combat confirmations and records activity at most every 30
seconds while armed, including target gaps. Off/Stop revoke it with combat.

Focused plan/protocol tests, 443 workspace tests (12 opt-in ignored), 279
headless tests, strict Linux/Windows GNU Clippy, formatting/diff checks and both
optimized builds pass. All 24 isolated Wine/Xvfb cases pass, including eight new
activity cases for exact ABI, independent permission, check/no-event, background,
replay, guard, cancellation, expiry, Stop and uncertain-result suppression.
Independent native_activity_review identified missing downstream vtable checks
and a source-capture expiry gap; both are fixed. Installation and live idle/Away
acceptance remain in progress; no live activity has been invoked yet.

The first installed live run validates the read-only native plan and records
successful original axis events with immediate idle=0 and consumed returns while
ability pairs continue. Recoverable guards exposed an activity cadence reset on
pause/configuration recovery; preserve the next scheduled activity across those
interruptions so automatic recovery does not produce extra camera impulses.
Explicit Stop still resets the schedule. Workspace tests, Linux/Windows lint and
the optimized companion rebuild pass for this small correction.

Local code commits: d1e61e5 (guarded activity) and 2bba345 (cadence through
recoverable guards). Installed the optimized companion byte-for-byte and one
immutable ABI5 host/DLL pair, retaining ABI4 for rollback. Read-only live
CheckActivity passed before the first original event. A 350.07-second bounded
watch collected 176 samples, zero Away samples and maximum idle 31.46 seconds
against the actual 300-second threshold. Seven early focus samples belonged to
the game; the last 322 seconds of focus samples belonged only to other apps.
The watch spans the cadence-only app upgrade. The final installed run separately
recorded eight consumed/reset-confirmed native activity events, 54 confirmed
ability cooldowns (42 slot 2, 12 slot 3), 37 target confirmations and zero hard
holds at evidence capture. Known preflight guards recovered without extra
activity impulses. The final companion and helper bytes match the tested builds;
one companion remains enabled. All 12 local-installer tests also pass.

The new game session began with Away clear, so recovery of an already-Away
character was not separately forced; the measured result establishes prevention
in this session. Physical Windows, long-session and general ability-pair lifetime
acceptance remain open. No desktop combat keys, game-memory patches, personal
snapshots or proprietary game files were committed; published packages are unchanged.

### Background native combat (2026-12-11)

User explicitly requests continuing combat while the game lacks focus. Lead owns
runtime/client/protocol/host/hook, UI wording, docs, integration, commits and live
installation. background_platform_guard (gpt-6.1-sol) owns only the two platform
combat adapters; background_fixture (gpt-6.1-sol) owns only the synthetic fixture
and isolated harness. No worker performs live game/desktop operations.

Background permission is scoped to the experimental native slot 2/3 bridge.
Process creation/hash and exact selected game HWND/thread proofs remain; Linux
still resolves the managed game window and Windows native host still pins it.
Broker and desktop-input focus guards are unchanged. ABI4 prevents mixing a
cached ABI3 helper with the new focus policy. Host --allow-background is explicit
and rejected outside an activated experimental game bridge or owned fixture.
Stop clears the permission. Chat/menu, owner/target/range/readiness, release,
cooldown, cancellation and uncertain-result latching stay unchanged.

Sixteen isolated cases passed: the previous twelve plus cast and target-selection
positive/negative cases with a separately owned foreground window. The harness
verifies its foreground PID/HWND before and after dispatch. All 438 workspace
tests passed (12 explicit opt-ins ignored), 274 headless tests passed, strict
Linux/Windows GNU Clippy and formatting/diff checks passed, and debug/optimized
helpers plus optimized companion built successfully. Offline background_final_review
(gpt-6.1-sol) found no actionable permission/lifecycle defects. Code: f7299aa.

Installed an immutable ABI4 host/DLL pair through native/current and upgraded the
companion byte-for-byte. Replaced the previous recorded instance normally and
preserved its explicit requested-on intent for the live test. During the initial
35-second observation, six slot 2 native pairs received release/cooldown
confirmation and five automatic target selections were confirmed. All 231
foreground samples belonged to companion, Steam or T3 windows, with no selected
game-window samples. The loop later continued through 32 confirmed pairs (27
slot 2, five slot 3), 24 target acquisitions, zero hard holds and zero focus-guard
errors; foreground sampling was limited to the initial 35-second interval.
It remains enabled. Broker/desktop-input behavior was not changed. Physical
Windows, minimized/stalled-game, general lifetime and long-session gates remain
open. Private runtime observations/binaries were not committed.

### Live auto-fire diagnosis and native preflight acknowledgement (2026-12-11)

User reports no auto-firing. Inspected the full recorded session (idle, unarmed),
then found the active user-launched second instance of the same updated binary.
Its visible toggle was on. Read-only samples showed the current range/loadout
conditions; a 25-second observation reproduced the actual failure: native
`Dispatch target outside declared range` latched as Blocked even though it was
raised before any original event. Initial slot 3 mismatched Gravity Well; it
later passed the unchanged loadout gate during the user-readied live test.

Lead owns protocol/client/hook/runtime, docs, integration, commits and live/local
installation. Worker native_guard_fixture (gpt-6.1-sol) owns fixture/build export
and isolated harness; native_guard_ack_review (gpt-6.1-sol) performs read-only
certainty review. Workers perform no game/desktop operations or nested work.
ABI3 adds Guarded only for a valid fresh activation with no original invocation;
each actual call site marks uncertainty first. Replay/invalid requests, panic,
partial calls and transport ambiguity remain held. Client pre-send failures are
known no-invocation. Runtime cools down only on the structured Guarded result,
never reason text. Code commit: 6befd73.

Validation: 437 workspace tests passed (12 explicit opt-ins ignored), focused
acknowledgement/runtime regression tests passed, 273 headless tests passed,
strict Linux/Windows GNU Clippy and formatting/diff checks passed. Twelve private
Wine fixture cases passed, including guarded cast/selection with zero events,
partial Down with mandatory single cleanup Up for each slot and no retry,
replay, expiry, cancellation, independent permissions and Stop. Windows GNU debug
and optimized helpers plus optimized companion build passed. A temporary unused
variable warning in an ignored live test was fixed and strict lint passed.

Closed the stale idle companion and the user's held instance normally, installed
one immutable ABI3 helper pair through native/current and upgraded the companion
byte-for-byte. Old ABI2 files remain for rollback; mixed versions fail closed.
With the user ready, one traced companion resumed the already requested-on test.
Observed 14 release/cooldown-confirmed native pairs (11 slot 2, three slot 3), ten
confirmed automatic hostile acquisitions, one native preflight guard that cooled
down and subsequently resumed casting, and zero hard holds. The loop continued
beyond eight casts and remained enabled; lost focus then inhibited inputs normally.
No desktop combat keys, game-memory patches or raw snapshots were committed.
General lifetime/server-damage/long-session and native Windows gates stay open.

### Recoverable guard cooldowns (2026-12-11)

User requests keeping the toggle on and treating safety guards as cooldowns.
Lead owns combat_input.rs/combat_view.rs, documentation, validation, local
installation and commits. Offline read-only workers combat_recovery_review and
combat_recovery_final (gpt-6.1-sol) review execution phases, cancellation races,
freshness and unknown-result holds; no worker performs live operations.

Requested-on intent is separate from execution permission. Known pre-dispatch
guard interruptions cool down and automatically rearm only after at least one
second and a new capture/sequence, retaining all exact-build/context/target/action
checks. Pause, missing data, lost focus, menus and config/session changes retain
the toggle; no invalid state authorizes a cast. Individual arm requests keep one
original deadline capped at 30 seconds. Off/Stop/F9 revoke intent and queued
recovery. Native delivery/release uncertainty or interrupted confirmation is
latched across updates until explicit reset; the toggle stays on but held.
Native ABI/helper interfaces and the production lifetime gate are unchanged.

Review identified stop/coalesced-request and F8 validation cancellation races.
Arm epochs and the anchored global Stop generation revoke extracted requests.
The F8 reset uses a checked epoch exchange under the mailbox lock, never adopting
an intervening pause/Stop. Final mailbox dispatch checks include temporary pause.
Tests cover new capture/sequence and cooldown boundaries, automatic resume,
unknown-result latching, queued request cancellation, F9, and the checkbox path.
Validation: 435 workspace tests passed (12 explicit opt-ins ignored), 273
headless tests passed, strict all-targets Clippy passed for Linux and Windows
GNU, and formatting/diff checks passed. Initial obsolete stop-on-inhibition and
status-queue assertions were updated to the new policy; new recovery/latching/
epoch assertions and the full suite then passed. No additional native calls or
live recovery acceptance are claimed; dispatch/helper code is unchanged and
reuses previous isolated/live evidence. General lifetime acceptance stays open.

Optimized companion build passed. The ownership-aware upgrader installed the
binary byte-for-byte, and the existing immutable ABI2 helper pair was verified.
The previous recorded companion closed normally; the update opened to Combat
with the toggle off. Its normal X11 window properties, ordinary launcher without
experimental startup, and absence of startup arming/execution were verified.
Existing settings and unrelated user scripts were preserved.

### Continuous session combat toggle (2026-12-11)

User explicitly removes the eight-attempt cap and requests indefinite combat
while toggled on. This supersedes the historical eight-attempt UI/runtime below;
it does not waive release/cooldown, focus/context or cancellation guards. Lead
owns combat_input.rs, combat_view.rs, application help, documentation, validation,
local installation and commits. Offline read-only worker continuous_combat_review
(gpt-6.1-sol) reviews cap removal, toggle cancellation, preserved guards and helper
compatibility. No worker performs live operations.

Removed the cast-budget policy and remaining-attempt UI. Automatic combat is an
explicit session-only toggle: turn on for one original 30-second initial arm
request, then continue indefinitely while conditions remain valid; turn off to
cancel. Stop, edits, pause/disconnect and faults retain existing suppression and
deliberate-rearm behavior. A fault remains visibly blocked until corrected;
there is no automatic retry. Native ABI2 dispatch/helper interfaces and the
production lifetime gate are unchanged. New actual-checkbox interaction coverage
uses an inert worker to prove toggle-on permission and toggle-off cancellation.
Validation: 432 workspace tests passed (12 explicit opt-ins ignored), 273
headless tests passed, strict all-targets Clippy passed for Linux and Windows
GNU, and formatting/diff checks passed. The actual checkbox test initially
exposed an unapplied test-render texture delta; fixed the inert harness cleanup,
then the interaction test and full suite passed. Native dispatch/helper code is
unchanged and reuses earlier live/fixture evidence. This change does not claim
extended live-session or general lifetime acceptance.

The optimized companion build passed and the ownership-aware upgrader installed
it byte-for-byte. The existing immutable ABI2 helpers match the tested build.
The previous task-owned companion closed normally; the updated normal companion
opened to Combat with its toggle off. Normal X11 window properties and no startup
arming/execution were verified. The desktop launcher has no experimental-start
flag. No additional live casts were sent during this update.

### Companion combat integration (2026-12-11)

User requests streamlining and installing the accepted bounded native workflow
inside the normal companion. Lead owns combat_view.rs, combat_input.rs,
application.rs, integration, documentation, verification, installation and commits.
Read-only workers combat_ui_review and combat_ui_final_review (gpt-6.1-sol)
review the startup/configuration/budget contracts without live operations or edits.
Existing native dispatch, target selection, lifetime gate and immutable helper
pair remain unchanged; generic combat acceptance is not expanded.

Normal launch stays disarmed. Combat offers Start/Stop, slot 2/3 preset and ability
toggles, optional hostile auto-targeting, remaining attempts and nearby roster;
generic editors and diagnostics are collapsed. First explicit Start creates one
experimental runtime; later Stop/Start, preset edits and preference Reset reuse
that budget. Unsupported or duplicate enabled action contracts prevent Start.
A single mailbox operation publishes enabled permission/config/snapshot together
with the original start deadline, avoiding both a startup race and deadline
renewal. Pending UI starts are cancelled by pause/disconnect; resuming does not
rearm. The explicit CLI convenience can wait only for its first connection.
Inert tests exercise these paths without game events. Review caught and lead
fixed pause/disconnect preserving a pending UI Start; its regression also proves
that the explicit CLI request waits only for its initial connection. The previous
user-test instance had expired its arm request without invoking any ability.

Validation: 431 workspace tests passed (12 explicit opt-ins ignored), 273 headless
tests passed, strict all-targets Clippy passed for Linux and Windows GNU, and
formatting/diff checks passed. Optimized companion build passed. An isolated
four-second Combat UI smoke opened a normal managed X11 window, requested no
native execution and exited cleanly. Earlier native live-cast/fixture evidence is
reused for unchanged dispatch/helper code; no additional live cast is claimed.

Implementation committed as a10de59. The ownership-aware local upgrader installed
the optimized companion byte-for-byte; both existing ABI2 helpers still match
the tested immutable build. The desktop launcher contains no experimental-start
flag. The previous task-owned test companion was closed normally and the updated
companion opened to Combat without experimental permission or arming. Its normal
X11 managed-window properties passed, and startup requested no execution. User
can now click Start experimental combat directly; no special launcher is needed.
Native lifetime/general-combat and Windows live-game gates remain open.

### Conditional auto-fire and native target acquisition (2026-12-11, bounded acceptance)

The user requests slot 2/3 firing when ready/off cooldown and a hostile target is
available, explicitly chooses automatic acquisition of a hostile NPC in range,
and authorizes bounded session-only experimental casts despite the unresolved
release-lifetime gate. One action at a time; stop on unconfirmed release or absent
cooldown change. This does not authorize permanently claiming lifetime safety.

Implemented pure nearest-eligible-NPC selection, exact original
UpdateLockTarget(Actor*) plans, ABI2 cast/target permission separation, and
session-only experimental arming/budget/confirmation. Default production remains
disabled. Existing targets are preserved. The execution evaluator pauses while
the runtime waits for confirmation so a different ready ability is not consumed
without dispatch. Worker ownership: autofire_rules owns pure planner/target plan
and runtime; native_host_fixture owns synthetic fixture/harness; activation_lifetime
provides offline call contracts; activation_transport_research reviews integration.
Lead owns shared interfaces, native transport, UI/application, live operations,
documentation and commits. No worker performs live operations.

Initial read-only/live preflight attempts stopped before any ability invocation:
metadata resolution exceeded its count/byte budget, Windows image-region path
annotations differed from raw VirtualQueryEx metadata, and external-reader
per-read identity queries exceeded the in-process deadline. Corrected those
integration faults while preserving full predicate checks and the 70 ms deadline.
Native metadata permits 8192 reads/1 MiB; individual reads remain at most 4096.
The in-process guard uses a bounded local read adapter after the DLL's independent
process/build/thread proof; external readers retain their existing identity checks.

Eight private Wine fixture cases pass, covering independent targeting permission,
one selection, no ability events in target-only mode, duplicate/replay rejection,
deferred cancellation/expiry and Stop. Live target-only testing preserved an
already-selected target and did not invoke selection; this is not acquisition
acceptance. Later live native selection did acquire a hostile target and a newer
snapshot confirmed its exact identity. Both slot 2 Birds' Blitz and slot 3 Gravity
Well dispatched original events, showed held bit 0 -> 1 -> 0 and received fresh
positive cooldown confirmations. A subsequent loop repeated slot 2 cooldown
cycles and replacement hostile acquisition without desktop ability keys. The
final bounded loop completed eight native pairs (seven slot 2, one slot 3), five
confirmed target acquisitions and all eight release/cooldown confirmations, then
stopped on its exhausted budget. The final cooldown confirmation is recorded in
the budget-stop reason. Both the game and companion remained running; no further
actions were sent after that stop.

Corrected map/combat generation coupling and transient baseline handling: map
capture failures no longer invalidate combat identity. Missing readings inhibit
inputs for at most two seconds from the last complete baseline; known unsafe
values still stop immediately, and incomplete samples never renew the deadline.
Postcondition confirmation waits within its original two-second limit and never
permits overlapping dispatch. The evaluator does not consume another ready
ability while awaiting confirmation. A superseded auto-target configuration
invalidates dispatch through the authorization epoch and newest-mailbox check.

The optimized companion is installed byte-for-byte through the ownership-aware
upgrader. The matching immutable ABI2 helper pair is selected through the local
native/current symlink. Default startup remains disabled; explicit
--experimental-combat is session-only and bounded to eight attempts. Helper
release packaging/rollback, complete lifetime safety, general combat C4 and native
Windows live-game acceptance remain open.

Local commits: d0f757e records the pure target planner and cooldown arbitration;
eed290c records ABI2 targeting, bounded experimental native execution, context
recovery and integration fixes.

Validation: 426 workspace tests passed (12 explicit opt-ins ignored), 273 headless
tests passed, eight private Wine fixture cases passed, strict all-targets Clippy
passed for Linux and Windows GNU, and formatting/diff checks passed. Optimized
companion and helper builds passed. Installed companion and both helpers match
their optimized build bytes. The managed companion window is normal X11 with
override_redirect=false. Local live evidence remains private and uncommitted;
no raw game memory or proprietary binaries were added to Git. The companion is
left open at its deliberate budget stop; another bounded session requires an
explicit restart, and a fault/unknown result must not be blindly retried.

### Historical specification-only milestone

Authorized phase: specification/planning only. The user clarified that actions
mean configurable automatic attack, block, dodge and ability inputs. No current
request authorizes implementation, live experiments, installation or publication.

- `combat_spec_review`, explicitly selected `gpt-6.1-sol`: read-only analysis of
  existing native/session/Broker input contracts and combat design risks. No owned
  files. Prerequisites: current SPEC/ROADMAP, AGENTS conventions and user action
  choice. Shared proposed interface: one read-only session -> coherent combat
  observation -> pure range/rule evaluator -> expiring intent -> guarded desktop
  executor. Required evidence: file-grounded reuse/limitations, validity/range/
  action hazards and acceptance gates. Stop at report; no edits, live reads,
  desktop input, Git operations or nested workers.
- Lead owns SPEC.md, ROADMAP.md, TASKS.md and the narrow scope clarification in
  AGENTS.md, document consistency checks, final review and the local commit.

Worker completed its read-only report: current native samples do not establish
monsters, hostility, targets, cooldowns or cues. Broker one-shot text input does
not establish combat holds/chords, input arbitration or fault cleanup. Lead
incorporated explicit lifetime/coverage, range-versus-eligibility, target binding,
three-valued rules, input ownership, release/Stop and per-platform evidence gates.

Planning acceptance and future tasks:

- [x] Define bounded monster observations, per-field freshness and scan coverage.
- [x] Separate proximity from validated action range, obstruction and targetability.
- [x] Define configurable actions/rules, dry run, expiry and deterministic arbitration.
- [x] Define default-disabled execution, rearm, input ownership and stop/cleanup.
- [x] Map C0-C4 prerequisites, offline checks and live acceptance into ROADMAP.md.
- [x] Finish final documentation consistency review and record validation evidence.
- [ ] C0: Prove exact-build actor/lifetime, hostility, target/context and action fields;
  establish numeric budgets before acceptance measurements.
- [ ] C1: Implement and prove bounded nearby-monster observation and world-space range.
- [ ] C2: Implement pure rules, replay fixtures and visible dry-run decisions.
- [ ] C3: Prove guarded taps/holds/chords, Broker exclusion and stop/release in isolation.
- [ ] C4: Obtain separate live-input authorization and validate each enabled action
  on the actual game/build/backend before packaging or publication.

Stop for this request: reviewed planning documents and a local coherent commit.
No combat capability is complete merely because the design is documented.

Validation: `git diff --check` passed. All four changed documents passed ASCII,
final-newline, balanced-fence and local-link checks; C0-C4 roadmap sections map to
pending tasks. The same gpt-6.1-sol worker independently reviewed the final diff
and found no actionable issues. Rust/build/runtime checks were not run for this
documentation-only change. No implementation or live-game acceptance is claimed.

### Offline recovery and local packaging (2026-10-14)

- The game has been closed by the user. Do not relaunch or perform live reads
  until a new game session is available. No live exit transition is claimed: the
  originally connected window was already closed when the process exit was checked.
- `native_reader`, `gpt-6.1-sol`, owns `src/session.rs` only: implement opt-in
  reconnect after unexpected process loss, for the exact previously attached
  executable fingerprint and one unambiguous fresh candidate. Manual Disconnect
  cancels recovery, pause never reconnects, generation/cancellation remain intact,
  and recovery retries are bounded/backed off. Expose a setter; lead wires UI.
  Use deterministic synthetic event/candidate tests; no game launch, live reads,
  settings or application edits. Stop at tested session module.
- `map_package`, `gpt-6.1-sol`, owns `scripts/install_local.py`,
  `scripts/test_install_local.py`, and `docs/local-install.md`: reversible
  user-local install/upgrade/uninstall and rollback of this app's binary/desktop/
  icon, preserving unrelated files and user maps/settings. Use private ownership
  metadata and hashes; reject symlink/traversal and unknown occupied destinations.
  Tests use temporary prefixes and synthetic binary/assets. Include optional
  monitor placement and explicit source/build commands. No actual user installation
  or Git operations; lead owns target-machine validation.
- `map_ui`, `gpt-6.1-sol`, performs a read-only offline-readiness audit across
  SPEC.md, ROADMAP.md, TASKS.md and current code. Identify concrete first-release
  work still possible without the game, distinguishing required implementation
  from live validation and deferred optional features. No file edits or nested
  workers; return prioritized file-level findings and achievable offline gates.
- Follow-up `map_ui` owns `src/api.rs` for a bounded reference client with typed
  sanitized failures, exact-key cache and original receipt timestamps, rate-limit
  cooldowns honoring Retry-After, and capped transient retries within an eight-
  second request budget. Synthetic local HTTP/clock tests only. Lead adds the
  httpdate dependency and wires the client into the existing API worker.
- Follow-up `native_reader` owns `src/maps.rs` for structured per-entry calibration
  version/profile/confidence/error evidence and effective marker-confidence
  gating. Preserve schema-1 compatibility as experimental-only; incompatible
  profiles cannot place markers. Lead adapts importer/UI/tests to the agreed
  types. No live profiles are promoted and no assets are rewritten by workers.
- Follow-up `map_package` owns `src/map_import.rs` and `src/map_view.rs`: add
  cooperative cancellation to background imports/catalog work and shutdown, clean
  incomplete outputs, and synthetic cancellation tests. Coordinate calibration
  constructor changes with the lead; no game launch or private asset commits.
- Lead owns UI settings, documentation/status, CI integration and Git. All checks
  and independent review precede the next authorized PR/merge; no release upload.

### Map foundation implementation (2026-10-13)

- `map_foundation`, `gpt-6.1-sol`: owns `src/maps.rs`; implement bounded local map
  catalog schema, affine fit/project, exact context matching and stale/session
  marker gating with synthetic tests. Prerequisites: SPEC map contract and shared
  types agreed below. No live proof or bundled assets. Stop at tested module.
- `settings_foundation`, `gpt-6.1-sol`: owns `src/settings.rs` and `assets/` desktop
  entry/icon only; validated XDG settings load/save and sanitized diagnostics
  helpers with corruption/error tests. No UI wiring or manifests. Stop at module
  plus installable source assets, no desktop installation.
- `map_ui`, `gpt-6.1-sol`: owns `src/map_view.rs` and `src/bin/window_probe.rs`;
  integrates the tested catalog/settings modules, background asset loading, map
  browsing controls and calibration UI. No live profile claims; synthetic UI
  checks and clean shutdown required. Follow-up wires experimental native readings
  and background local-map import, keeping marker approval with the lead. No other
  files or shared types changed.
- `native_reader`, `gpt-6.1-sol`: owns `src/native.rs`; implement a fingerprint-
  gated experimental local-player sampler from lead-observed reflection facts.
  Validate object/field metadata and double-read ownership around samples; expose
  experimental position/resources separately from supported map validity. Only
  synthetic tests, no worker live reads or promotion to a supported profile.
- Follow-up `native_reader` owns `src/session.rs` for lead-approved experimental
  sample integration: one background reader, 250 ms bounded cadence, pause/loss
  invalidation, stale samples and independent status. A follow-up resolves only
  the two observed area keys from visible streaming audio/designer packages,
  retaining them as experimental context and rejecting mixed transitions. Preserve exact API source
  boundaries and test generation/owner changes. No UI/Git/live actions.
- Follow-up `native_reader` owns `src/session.rs` for a bounded independent API
  worker so slow reference requests do not interrupt local sampling. Preserve
  generation checks, command accounting, cancellation and joined shutdown; test
  responsiveness against a deliberately delayed local synthetic HTTP server.
- `map_package`, `gpt-6.1-sol`: owns `docs/local-map-import.md` only; inspect
  installed map-package metadata and public decoder specifications to establish
  a bounded local-only import route. No live memory, asset copies in Git, game
  execution, redistribution, shared code edits or nested workers. Report exact
  package format, dimensions/coordinate metadata, existing tools and limitations.
  Follow-up adds `src/map_import.rs`: bounded local installed-package import for
  only the two test areas using independently implemented metadata parsing and
  LZO/BC1 decode, private output assets and synthetic corruption tests. No game
  assets in Git; imported calibrations remain experimental until verified.
- Follow-up `map_ui` owns `src/map_view.rs`: automatic exact-context selection
  while following, an explicit Browse/current-area mode, larger usable map canvas,
  and regressions for stale/unavailable context. Experimental markers must never
  be labeled verified. Lead owns application wiring and live acceptance.
- Follow-up `native_reader` owns `src/memory.rs` and `src/native.rs`: reduce
  measured polling overhead with bounded scatter reads, preserving process
  identity, readable-range, partial-read and sample-generation checks. Synthetic
  self-process tests only; lead measures real sampling cost. No session/UI edits.
- Lead owns public module wiring, dependency selection, CI,
  live discovery, documentation and final validation. No worker live reads,
  commits or nested workers. Research source offsets failed the current build;
  no profile is enabled by those candidates.

### Continued implementation and publication (2026-10-13)

The user authorized publishing/merging completed progress and continuing toward a
working map without routine questions. Existing live acceptance gates remain.

- `location_research`, `gpt-6.1-sol`: read-only Phase 0/2 research of primary
  sources and public reader structures for controlled-player location/context.
  Prerequisites: current SPEC and map feasibility evidence. No owned source files
  or shared-contract changes. Return sources, bounded experiment proposals and
  limitations; stop before live reads, edits or nested workers.
- `map_sources`, `gpt-6.1-sol`: read-only Phase 0 map-source/calibration research
  for Gotham and one instance, including a local asset import route. Same plan
  prerequisites; no file ownership. Return verified sources, coordinate evidence
  and limits; stop before asset downloads, live actions, edits or nested workers.
- The lead owns live discovery, integration and publication. A built-in Codex
  review covers all progress against the remote main branch before the initial PR.


### Completed verification slice (2026-10-13)

The user requests continuation until actual application/character information can
be checked. Integrate process/build/access diagnostics and explicitly sourced API
reference fields with a bounded, resumable memory-name experiment. This does not
promote a name-string occurrence to current-character identity, nor bypass live
profile/map gates. Independent shell/API work proceeds while discovery continues.

- `discovery_v2`, `gpt-6.1-sol`: owns `src/discovery.rs`, `src/memory.rs`, and
  `src/bin/probe.rs`; efficient bounded reads and resumable name search, synthetic
  boundary/cancellation tests. Uses existing process identity/fingerprint types.
  No live reads, personal fixtures, shared manifests, commits, or nested workers.
- `reference_client`, `gpt-6.1-sol`: owns `src/api.rs`; typed bounded dcuobot-api
  reference lookup with exact name/world matching, optional field handling, and
  synthetic response tests. Reads API source but does not modify it. No personal
  response fixtures, shared manifests, commits, or nested workers.
- `verification_ui`, `gpt-6.1-sol`: owns `src/bin/window_probe.rs`; usable session
  controls, real diagnostics, clearly separated memory evidence/API reference,
  application About/settings and honest Map state, against the lead's controller
  interface. No live launch, shared manifests, commits, or nested workers.

The lead owns `src/session.rs`, shared API contracts, Cargo/lib wiring, live tests,
sanitized documentation, integration checks, and commits. Workers stop at their
bounded components; the lead integrates and validates the user-verifiable slice.
Follow-up `reference_client` review is read-only across session/discovery/UI
integration: check cancellation, stale results, queue bounds, source labeling,
and shutdown. No file ownership or live actions; report issues to the lead.

Assignment results: all three workers completed the owned files above. The lead
integrated the controller and UI, passed 34 tests plus format/lint/build, and
verified the populated Character and Diagnostics tabs on the live desktop. The
reviewer identified pause/lookup status and process-selection identity issues;
the lead fixed both with regression tests and the reviewer confirmed resolution.
The user confirmed the displayed API character details match the game. Supported
active-character memory fields and all location/map gates remain pending.

Use the phase assignments in ROADMAP.md and worker rules in AGENTS.md. For each
delegated assignment, add a record here containing phase, worker/model, bounded
deliverable, prerequisites, owned files, shared interfaces, required checks, and
stop point. At completion, record changed files, check results, unresolved limits,
and lead review/integration evidence. Keep implementation tasks pending until their
exit criteria pass; planning and worker review do not demonstrate live capability.

Completed assignment: `review_worker_plan`, explicitly spawned on `gpt-6.1-sol`,
reviewed the phase split and coordination risks. Its scope was read-only planning,
with no owned implementation files or further delegation. It recommended separate
memory, map, UI, API, and review work after shared contracts are agreed, one live
operator, and lead-owned integration. The lead incorporated those recommendations.
A final read-only worker review found no actionable consistency issues in the
three changed planning documents. No implementation worker ran during that review.

## Phase 0

Implementation assignments (2026-10-13):

- `memory_probe`, `gpt-6.1-sol`: owns `src/process.rs`, `src/memory.rs`, and
  `src/bin/probe.rs`. Implement bounded process discovery, executable identity,
  read-only reads, and metadata-only probe output with synthetic tests. Shared
  contract: independent library modules exposed by lead-owned `src/lib.rs`, no
  supported character profiles yet. Requires the lead's Cargo scaffold. Stop at
  a tested probe; no live game reads, scanning, desktop changes, or commits.
- `window_probe`, `gpt-6.1-sol`: owns `src/bin/window_probe.rs`. Implement a small
  egui/X11 managed-window feasibility probe using the lead's dependency choices.
  No dependency on memory observations; show explicit unsupported status, ordinary
  input and resize controls, and optional bounded smoke-test lifetime. Verify
  compilation/API behavior, but leave live launching to the lead. Stop at the
  prototype; no full application, shared-file edits, or commits.
- `map_feasibility`, `gpt-6.1-sol`: owns `docs/map-feasibility.md`. Research map
  source/provenance and a bounded outdoor/indoor calibration experiment using
  public primary sources. No source assumptions imply permission or live support.
  Requires SPEC.md's location contract; no application interfaces to change.
  Return source links, unresolved requirements, and proposed experiments. Stop
  before asset acquisition, game interaction, implementation, or commits.

The lead owns Cargo files, library wiring, integration, live desktop/process
experiments, documentation/status, final format/lint/test/build gates, and commits.
The lead also owns `scripts/check_x11.py` for bounded startup/relaunch checks.
The memory assignment includes `search-name`, a bounded stdin-based exact-byte
discovery experiment, with synthetic matching tests and no live profile claims.

- Follow-up `map_feasibility` review, still `gpt-6.1-sol`: read-only review of
  the completed process/memory/CLI implementation and lead smoke checker. Check
  bounds, identity ambiguity, error handling, sensitive output, and unmet gates.
  No file ownership, edits, live reads, commits, or further delegation. Return
  actionable findings for lead resolution before committing.

Assignment results: all three implementation/research workers completed their
bounded deliverables. The memory worker fixed the live Wine mapping assumption
and the reviewer's stale-mapping finding, with regression tests. The window worker
fixed frame filling after lead visual inspection. The lead integrated the probes,
resolved the all-target lint warning, passed 14 tests plus format/lint/build, and
ran the live header, bounded search, keyboard, and window checks recorded in
docs/phase-0.md. The reviewer confirmed its finding resolved. All live profile
and map capability claims remain unsupported.

- [x] Build bounded process/memory and managed-X11 feasibility prototypes with synthetic tests.
- [ ] Record running DWM-Titus revision, monitor layout/scaling, companion monitor/tag, and game display mode.
- [x] Record launcher, Wine/Proton version, executable build, and architecture.
- [x] Identify the candidate game process and establish a bounded read-only header-access path.
- [x] Verify exact pre-map X11 identity, normal type, and override redirect off over two launches.
- [ ] Demonstrate a known character value across three launches.
- [ ] Prove player position and map/instance/floor context in an outdoor area and an indoor instance.
- [ ] Inventory first-release areas/layers and identify usable assets, provenance, and distribution status.
- [ ] Calibrate prototype maps against independent landmarks and set accuracy/latency budgets.
- [ ] Prove `override_redirect=false`, normal window type, and DWM management across recreation.
- [ ] Verify stable X11 identities and monitor/tag placement, including relaunch.
- [ ] Prove ordinary input, resizing/tiling, focus cycling, and no focus theft from updates.
- [ ] Validate visible updates on the other monitor during windowed and fullscreen gameplay.
- [ ] Validate independent window visibility and session status across game focus/exit/restart.
- [ ] Validate scaling, monitor-disconnection recovery, and rendering with/without Picom.
- [ ] Record findings, performance baselines/budgets, backend decision, and blockers.

## Phase 1

- [x] Scaffold Rust modules and install/prove required development tooling.
- [ ] Implement configuration, diagnostics, observation types, and lifecycle states.
- [x] Build shared session controls/status, Character/Map/Diagnostics tabs, and Settings/Help/About/Quit.
- [x] Define versioned location/map-catalog schemas and bounded asset handling.
- [ ] Implement replay fixtures and error-path tests.
- [ ] Validate keyboard navigation, all tab states, config recovery, and worker shutdown offline.
- [ ] Add passing build, formatting, lint, and test CI.

## Phase 2

- [ ] Discover and validate identity fields.
- [ ] Investigate CR, skill points, maximum/current health, and power independently.
- [ ] Discover player position, zone/instance/layout/floor context, and optional heading independently.
- [ ] Implement profile fingerprints, bounded decoding, and invalidation.
- [ ] Validate transitions, partial reads, ambiguous signatures, and PID reuse handling.
- [ ] Validate location across outdoor/indoor routes, floor changes, teleports, and repeated instance entry.
- [ ] Reject mixed/late session or zone observations and unsupported location contexts.
- [ ] Record field-level live evidence and regression fixtures.

## Phase 3

- [ ] Implement typed character/reference API client and exact identity matching.
- [ ] Implement comparison states, freshness handling, caching, and retry limits.
- [ ] Evaluate timestamp, identifier, and equipment-slot contract gaps.
- [ ] Pass mismatch, ambiguity, stale-data, outage, and rate-limit tests.
- [ ] Verify API failure leaves local Character/Map readings usable and old responses cannot change current identity.
- [ ] Record live API cross-check evidence.

## Phase 4A: Application shell and Character

- [ ] Implement the proven character panel and data-status display.
- [ ] Finish session selection, connect/disconnect, pause/resume, reconnect, and error recovery.
- [ ] Add responsive layout, adjustable UI scaling, and saved UI preferences.
- [ ] Complete icon/theme, settings, diagnostics/export, help/About, and clean close behavior.
- [ ] Validate no-game/loading/stale/error states, keyboard-only use, and current-character resource bars.
- [ ] Preserve normal DWM management and repeat Phase 0 checks with the real panel.

## Phase 4B: Map and integrated acceptance

- [ ] Implement catalog matching, bounded asset cache, calibrated projection, and zone/layout/floor selection.
- [ ] Implement live marker, update age, zoom/pan, fit, follow/recenter, and labeled map/floor browsing.
- [ ] Complete declared first-release map coverage across open-world and indoor/instance areas.
- [ ] Validate marker accuracy at independent landmarks and measured update latency per supported map/layer.
- [ ] Test stale/paused/mixed samples, zone changes, wrong-floor browsing, and missing/corrupt maps.
- [ ] Prove Character/Map share one session and tab changes neither duplicate readers nor leak old results.
- [ ] Validate full-session use and recovery on the target desktop.
- [ ] Measure overhead with Map visible/hidden and API offline against Phase 0 budgets.
- [ ] Capture sanitized visual acceptance evidence for all tabs and lifecycle/error states.

## Phase 5: First-release packaging

- [ ] Complete the supported environment matrix, map coverage, and extended-session tests.
- [ ] Package desktop entry/icon, help/About/credits, XDG storage, and diagnostic export.
- [ ] Document DWM-Titus monitor/tag setup, display recovery, and configuration rollback.
- [ ] Document map sources/permissions, local asset installation, supported areas, and calibration versions.
- [ ] Validate desktop launch/close, install/removal, package/profile/map rollback, and unsupported updates.
- [ ] Complete release checks; publish only with explicit authorization.

## Phase 6: Later optional features

- [ ] Select initial combat and quality-of-life features.
- [ ] Prove event sources and replay correctness before presenting analytics.
- [ ] Implement selected features in small increments with relevant evidence.
- [ ] Record deferred features and their missing data requirements.

## Evidence log

Implementation validation is recorded below and in docs/phase-0.md. Add dated entries per phase with commit,
environment, checks, observed results, and unresolved limitations. Do not mark
tasks complete solely because code was written.

### 2026-10-13: DWM-Titus overlay planning review (superseded)

Historical evidence for commit `c2a3457`. The overlay requirements below were
superseded by the managed companion-window decision recorded in the next entry.

- Read-only inspection found Fedora 44, `XDG_SESSION_TYPE=x11`, a running `dwm`
  process, and `picom --backend glx`. The installed `dwm -v` reports `dwm-0.7.2`;
  the exact running build and unmanaged stacking capability remain to be proven.
- Existing DWM-Titus rules place `steam_app_24200` on tag 4, monitor 0, and include
  a WFHelper unmanaged-overlay stacking rule. The DCUO overlay needs its own
  identity/rule and visibility tracking; it cannot inherit the game's rules.
- The inspected Picom configuration enables fullscreen unredirection with a
  500 ms delay. DCUO transparency and stacking across that transition are untested.
- Reviewed the upstream DWM-Titus overlay documentation and winit 0.30.13 X11
  creation API linked in SPEC.md. Updated planning only; no desktop configuration
  or application code changed. All live Phase 0 acceptance checks remain pending.
- Documentation validation: whitespace, ASCII, code fences, relative links, and
  the four added external references passed. Scope/acceptance consistency was
  reviewed across SPEC.md, ROADMAP.md, TASKS.md, and README.md. Rust build/lint/test
  gates are not applicable until a package exists; live checks need the prototype.

### 2026-10-13: Managed companion-window plan

- Replaced the overlay scope with a normal DWM-managed X11 window on a separate
  monitor, at the user's request. DWM owns window placement, tags, and focus.
- Removed active transparency, click-through/edit-mode, fullscreen stacking, and
  game-relative visibility requirements. Added independent session-status display,
  normal input, two-monitor operation, and monitor-disconnection recovery checks.
- The actual companion monitor/tag and startup rule remain Phase 0 setup choices.
  No application code or desktop configuration changed; live validation is pending.
- Documentation checks passed for whitespace, ASCII, code fences, and relative
  links. Reviewed all six repository documents for consistent scope; obsolete
  requirements remain only as explicitly superseded history or exclusions.
  Rust build/lint/test gates remain inapplicable until a package exists.

### 2026-10-13: Full application and live-map planning review

- Expanded the shell to Character/Map/Diagnostics tabs with shared session
  controls, settings, lifecycle states, accessibility, help, and desktop packaging.
- The user selected open-world and indoor/instance maps for the first release.
  Added independent location discovery, asset provenance, map/floor matching,
  calibration, coverage, and live acceptance requirements. All remain unproven.
- Inspected dcuobot-api at `060908d`: CharacterResponse and CensusCharacter have
  no live position/zone/floor fields. The official DCUO Census collection index
  was also reviewed; it does not establish a live-location or map-asset source.
- Moved first-release packaging ahead of optional combat analytics. Updated the
  plan only; no application, map assets, memory reads, or desktop changes were made.
- Documentation validation passed for whitespace, ASCII, code fences, relative
  links, and scope/phase consistency across all six documents. The added Census
  reference was reachable. Rust and live game/map checks were not run because
  the repository still has no application; those gates remain pending.

### 2026-10-13: Development worker planning review

- Used a `gpt-6.1-sol` subagent for a read-only review of parallel work and phase
  dependencies. Added explicit model selection and phase-specific assignments,
  with up to three extra workers when useful and within runtime limits.
- Defined file ownership, prerequisites, worker handoff evidence, single-operator
  live experiments, and lead-owned shared interfaces, integration, and commits.
  Preserved the managed two-monitor window and both first-release map categories.
- Reviewed the official subagent model-selection guidance linked in ROADMAP.md.
  No global settings, application code, game state, or desktop configuration changed.
  Phase 0 remains the next implementation step; all live feasibility gates remain
  pending.
- Documentation checks passed for whitespace, ASCII, code fences, local links,
  explicit worker model, and retained phases. The worker's final consistency
  review found no actionable concerns. Rust build/lint/test and live acceptance
  checks remain pending because there is no application package or prototype.

### 2026-10-13: First Phase 0 prototypes

- Added a locked Rust package, bounded read-only memory/process primitives,
  metadata inspection and experimental name-search CLI, a managed X11 window
  prototype, and a two-launch smoke checker. No profiles or API integration exist.
- Ordinary user access read and matched the live 64-byte DCGAME.EXE header.
  Exact-name searches stopped at their time bounds without matches; active
  character identity, all character fields, and location remain unverified.
- Two live launches passed the X11 property contract on HDMI-0 while the fullscreen
  Gamescope host occupied DP-0. Keyboard tab/input and background-focus checks
  passed. The full DWM/game/compositor/recreation matrix remains pending.
- Format, strict all-target Clippy, 14 tests, workspace build, optimized memory
  build, and fixed-header access passed. Independent review's stale-mapping
  issue was fixed and confirmed. See docs/phase-0.md for commands and limits.
- Map research found no advertised DCUO map collection in the inspected Census
  index. Asset permissions, coordinates/context, inventory and calibration remain
  unresolved for both required map categories; see docs/map-feasibility.md.
- No game actions, desktop policy changes, publication, or personal-data commits
  were performed. Phase 0 remains incomplete; continue bounded discovery and the
  live acceptance matrix before selecting the production backend or profiles.

### 2026-10-13: User-verifiable character and diagnostics slice

- Integrated the exact API reference client, bounded resumable name discovery,
  single session worker, process controls, and populated application tabs.
- Live read-only discovery found 16 unique UTF-16 name occurrences after
  14,446,592 bytes, stopping at the candidate cap. This does not establish
  active-character ownership or verify memory-backed stats.
- The user confirmed the displayed API name, power, combat rating and skill
  points match the character sheet. The Diagnostics tab shows actual process,
  executable fingerprint/header evidence and application/backend information.
- Format, strict all-target Clippy, 34 tests and workspace build passed. The
  optimized probe completed the bounded live search. Two nested-X startup/exit
  checks passed, and live window properties retained the managed X11 contract.
- Independent review findings were fixed, regression-tested and confirmed.
  Personal observations/captures remain outside committed files. The populated
  window is left open for user verification. See docs/verification-slice.md.
- Current-character profiles, live resources, location, calibrated maps and the
  complete desktop acceptance matrix remain unproven; no phase is declared done.

### 2026-10-13: Experimental live-map slice

- PR #1 merged the character verification slice as `d46416b`. User authorization
  covers subsequent validated progress PRs and merges, without release publication.
- Added build-gated read-only local-pawn resources/position, independently scheduled
  API requests, persistent settings, map catalog/projection and a bounded importer.
- Two real private imports passed: 600 Gotham tiles and six Old Gotham Subway
  tiles, with catalog/image checksums and private output permissions. No game
  artwork, personal observations or memory dumps are staged.
- Gotham streaming context and one paired in-game marker landmark matched.
  The real companion displayed the live preview, zoom and Follow on HDMI-0.
  Indoor marker, movement and multi-launch validation remain pending.
- See docs/live-map-preview.md for demonstrated behavior and remaining gates.
  Format, strict all-target lint, 65 workspace tests, 53 non-window tests, build
  and two nested-X startup/shutdown checks passed. One local-asset test is opt-in
  and was separately run twice. Independent review is in progress.

- The user confirmed the live Gotham marker follows movement in the correct place.

- Independent Codex review found three actionable defects: name-search progress
  reset on native errors, bare catalog paths, and timestamps assigned after
  validation. Fixed all three with relevant regression checks. The supplemental
  CodeRabbit invocation could not start; it is not a required repository gate.
- Added bounded scatter reads to reduce polling cost while preserving fresh
  mapping/PID checks and all-or-nothing partial-read handling. Warm optimized
  samples in the currently observed unsupported instance took 9-10 ms; a renewed
  outdoor performance comparison remains pending. Updated local gates pass
  70 workspace tests and 58 non-window tests, format and strict all-target lint.

- Second independent Codex review found a repaint-timing gap at slow UI settings.
  Live refresh is now capped at 250 ms and scheduled no later than the current
  sample expiry; the regression test passes. The optimized companion measured
  7.8% of one CPU core over ten seconds in the current instance. Pause/Resume
  restored resources; the unsupported-area marker remained correctly hidden.

- User explicitly set the stopping point: continue unattended until all useful
  work possible without a running game is exhausted. Do not relaunch the game;
  stop at the remaining live-only checks and report them precisely.

## Offline hardening integration evidence (2026-10-14)

All three follow-up workers completed their recorded ownership scopes. The lead
integrated persistent API receipt/source state, opt-in reconnect settings, reset,
calibration profile gating and sanitized diagnostics. Installer commit `00df5fb`
passed all 12 isolated tests. Workspace, minimum-toolchain and actual offline
window/import/install measurements are recorded in
[offline hardening](docs/offline-hardening.md). Independent review found a stale
process selector after recovery; the lead fixed it with PID-reuse regression
coverage. Full phase checkboxes remain pending live acceptance. No game was
launched, no live snapshots/assets were committed, and no release was published.

## Instance coverage continuation (2026-10-14)

The user relaunched the game and requests instance maps. The lead observed a
unique loaded audio/designer context for MHDT0107; the prior unsupported instance
was MPYR0242. Both have locally installed UI map packages. No name/coordinates or
artwork will be committed. Existing calibration remains experimental.

- `map_package`, gpt-6.1-sol, owns src/map_import.rs only: inspect local metadata
  and extend bounded import for MHDT0107 and MPYR0242 alongside the original two
  maps, requiring supported package/grid structure and synthetic regressions.
  No live reads, application control, Git, or nested workers. Report metadata and
  constructor changes; lead validates private imports and live alignment.
- Lead owns native area allowlist, application integration, live read-only
  validation, documentation, review and authorized publication.

Instance continuation result: the worker extended private import to all four maps,
including the single-tile MHDT0107 grid and the MPYR0242 main overview. The lead
verified the restarted build, wired exact streaming contexts and installed the
expanded private catalog. The user explicitly confirmed that the current indoor
map and marker match and track movement. This is qualitative acceptance for
MHDT0107, not validated calibration, all-instance coverage or floor proof.
Workspace tests: 96 passed (one local-asset opt-in test separately passed), 75
non-window tests passed; format, strict Clippy and builds passed.

## Automatic installed-instance coverage (expanded user requirement)

The user requires ALL instances with live updates. The four-map extension alone
is insufficient. The installed UI/MAPS tree has 313 main map packages. Implement
bounded per-area import on demand and explicit unsupported-format diagnostics;
do not claim universal live calibration or floor proof from package inventory.

- `map_package`, gpt-6.1-sol, owns src/map_import.rs: inventory all 313 installed
  main packages offline, report metadata/texture format coverage, generalize a
  bounded per-area cancellable importer for standard main overviews, and provide
  safe reusable private output caching. Keep four-map API compatibility. Report
  concrete unsupported cases and shared API before integration. No live reads.
- `native_reader`, gpt-6.1-sol, owns src/native.rs only: replace four-area gate
  with strictly validated unique visible audio/designer area identity, preserve
  build/ownership/generation/ambiguity checks. Unknown contexts remain experimental
  and cannot draw a marker without a matching imported catalog. Synthetic tests.
- `map_ui`, gpt-6.1-sol, owns src/map_view.rs: auto-load/import the current area
  through the existing bounded worker, generation-safe transitions, bounded
  per-area caching, no duplicate jobs/retry loops, retain manual Browse mode.
  Coordinate importer API; expose source configuration setter to lead. Synthetic
  switch/failure/stale-result tests. No live game reads or desktop control.
- Lead owns settings/application integration, scope/evidence documents, live
  verification and Git/review/publication. Workers do not spawn nested agents.


Automatic coverage integration evidence (2026-10-14): all three workers completed
and the lead inspected their changes. All 313 installed main overviews passed
actual decode, catalog/image validation and stable cache reuse (no residual
staging directories). Lead review caught a scale-four resizing defect; the fix
has a pixel-level regression and the full 313-area check was rerun successfully.
Starting with empty catalog/source, the release auto-detected the installation
and loaded MADV155 in the background; Map displayed its overview and fresh
experimental marker. No game input was sent. User-local installation upgraded.

Local gates: format, strict workspace/all-target Clippy (Rust 1.96 and 1.95),
111 workspace tests, 79 no-default library tests, workspace/release builds,
12 installer tests, two nested-X managed-window launches and documentation links
passed. Three local-asset tests are opt-in; all were separately exercised against
private local files (initial four-map import, metadata inventory, and corrected
313-area actual imports). Area switching is covered synthetically; all-instance
live alignment, auxiliary floors and the full desktop/profile matrix remain open.
Independent review found stale source-dependent catalog reuse after pausing and
changing the map source. Fixed unconditional source invalidation and added a
context-loss regression; 111 workspace tests and strict lint/builds pass.
A second review found Browse could remain blank after context loss or cancelling
an automatic asset load. Browse now reloads its selected asset; both paths have
regression coverage. A third review found saved automatic catalogs bypassed
source fingerprint checks on startup. Automatic catalog reuse now requires a
successful per-launch source check; a regression covers first-load and checked
reuse. Final independent Codex review found no actionable regressions.
All 111 enabled workspace tests, format and strict Clippy pass. The reviewer did
not run private local-asset/live checks; lead evidence above covers those.
Authorized PR publication and remote checks follow.

## Map blinking correction (2026-10-14)

User reports repeated map refresh/blinking. Lead owns map_view.rs: decouple static
map texture lifetime from transient location validity, retain marker gating and
cancel stale jobs. `map_ui` (gpt-6.1-sol) owns application.rs only: stabilize the
Map evidence header geometry across missing/fresh samples; regression for layout
if practical. No game input or live reads by worker. Lead owns live validation,
local gates, review and the already-authorized PR/merge workflow.

Blinking fix evidence: transient sample loss and same-area generation changes
now retain the static map texture, zoom and pan, while marker freshness remains
independently gated. A positively different area still clears the old texture
and cancels obsolete work. Header and map status rows keep stable height across
missing/fresh samples; full clipped status text is available on hover.

113 workspace tests, 79 no-default library tests, strict Clippy on Rust 1.96/1.95,
format and workspace/release builds passed. Regression coverage exercises twenty
sample-loss/recovery generations without texture reload or pan/zoom reset, actual
area changes, and header geometry at three widths. On the installed X11 build,
Pause retained the Gotham map while removing its marker; Resume restored it.
Twelve live frames differed from the paused map region by at most 0.016%, confined
to the marker, without blanking or displacement. Captures remain private.
Independent Codex review found no actionable regressions; supplemental CodeRabbit
reported zero findings. The reviewer did not repeat live checks; lead evidence
above covers the installed application. Authorized PR/CI/merge follow.

## Nearby collectible observation (2026-10-14)

User requests marking the ground investigation/interactive spawn if exposed.
Bounded read-only discovery found the controller's potentialInteractable refers
to a nearby DCServerPhysicsObject whose DamageObj definition is the blue
magnifying-glass asset. User confirmed the visible spawn is blue. This authorizes
an experimental nearby blue collectible marker, not global collectible discovery,
interaction automation, persistence, or collected/uncollected classification.

- `collectible_reader`, gpt-6.1-sol, owns src/native.rs: expose optional
  Collectible { position: [f32; 3] } on Sample, validate exact build/reflection,
  candidate identity/world/location/definition before and after reads, restrict
  to observed blue asset. Errors omit collectible without breaking player reads.
  No live reads, Git, nested workers; synthetic validation and handoff.
- `collectible_ui`, gpt-6.1-sol, owns src/map_view.rs: extra optional location
  argument on MapView::ui; project through existing freshness/context/profile
  gates and draw a distinct blue diamond ring with legend/tooltip. Preserve
  map stability and yellow player marker, including overlapping points. Tests.
- Lead owns application wiring, scope/evidence, the single live operator,
  integrated gates/review and already-authorized publication.

Collectible integration evidence: read-only discovery identified the controller's
nearby potential interaction candidate, its blue magnifying-glass definition,
and an independent world position. User confirmed the spawn is blue. The installed
application now displays a blue diamond ring at that live object's projected
position alongside the yellow player marker. No game inputs were sent.

Reader gates include the exact existing executable, reflected pointer/location/
world fields, class generations, hidden/deleted flags, same-world and bounded
proximity checks, and matching relevant identity/position data before/after.
Optional collectible work has a 250ms deadline and leaves player-read budget
headroom. One live probe succeeded; a later changing name table was correctly
rejected rather than publishing a mixed sample. The normal installed application
subsequently displayed fresh player and collectible markers together. This is
nearby candidate evidence, not zone-wide discovery or uncollected-state proof.

117 workspace tests, 82 no-default library tests, format, strict all-target
Clippy and workspace/release builds passed. Added regressions cover lifetime/
world/proximity/finite-value rejection, unchanged relevant snapshots despite
unrelated actor updates, and collectible projection/freshness/area/profile gates.
Private probes/captures remain ignored. The user explicitly confirmed that the
blue diamond matches the nearby spawn. Independent review precedes publication.
Independent Codex review found no actionable regressions. A supplemental review
suggested hiding the legend when no collectible is visible; retained the static
legend intentionally because it describes marker meaning, not presence, and
conditional rows would reintroduce the map displacement just fixed.

## Exposed ground spawn layer (2026-10-14)

User requests a toggle for all ground spawns exposed by the client.
- ground_reader, gpt-6.1-sol, owns src/native.rs: bounded incremental enumeration,
  lifetime/context checks, opt-in reader configuration, synthetic tests.
- ground_ui, gpt-6.1-sol, owns src/map_view.rs: multiple colored markers, projection
  gates, stable legend/geometry and synthetic tests.
- ground_session, gpt-6.1-sol, owns src/session.rs: propagate toggle and suppress
  delayed optional samples across off/on transitions without resetting the map.
- Lead owns application/settings, shared contract, live read-only checks, docs,
  full gates and authorized review/PR/merge. Workers do not perform live reads,
  desktop actions, Git operations or spawn additional workers.

Acceptance pending: saved toggle, no optional enumeration while off, multiple
current-world markers, bounded scanning, stale/hidden/unloaded rejection,
unchanged static map on toggles and full local/independent review gates.

Ground spawn integration evidence: the installed application displayed two live
blue diamonds, including an object outside the former interaction radius.
Toggling off immediately removed both while retaining player position, map
texture, zoom and pan. The map-region image difference was confined to the
51x36-pixel marker region. The preference persisted to the private settings file and remained enabled after
restarting the installed application.
No game input was sent, and private observations/captures remain ignored.

120 workspace tests and 84 no-default library tests passed, along with format,
strict Clippy on Rust 1.96/1.95 and workspace/release builds. Three unchanged
local-asset tests remain opt-in; their earlier passing evidence is retained.
Tests cover multiple independent projection gates, late optional samples across
off/on transitions, preference round trips and bounded recognized definitions.
The scan processes at most 4096 slots per step under a 100ms optional deadline,
with 250000 object and 256 candidate bounds. Candidates are freshly revalidated;
ordinary object allocations do not discard discovery progress. Unloaded objects,
unrecognized definitions and collection availability remain unsupported; other
colors have package evidence and synthetic coverage but no live acceptance.
Independent review and authorized publication follow.

Independent review identified candidate-refresh starvation, a scan stall on
invalid class metadata, and a toggle that applied unrelated pending settings.
Fixed rotating refresh with reserved discovery time, per-object failure progress
and isolated preference persistence. Added regressions for scheduling, interrupted
scan progress, saved-setting preservation and pending map settings. Updated local
gates passed: 124 workspace and 87 headless tests, strict Clippy on both toolchains,
format, whitespace and builds. Both nested-X managed startup/relaunch checks passed.
The installed application was upgraded again; repeat review is in progress.

Final independent Codex review found no actionable regressions after the fixes.
The reviewer repeated workspace tests, format, strict Clippy and diff checks;
live evidence remains the lead's installed-application checks above.

## Exobyte ground spawn follow-up

PR #7 merged the ground spawn layer as 6e96861 after clean independent review and
CI. The user now identifies an exobyte spawn beside the character. Read-only
inspection binds the nearby interaction actor to FXSM103_DAMAGEABLEOBJECT in
DFXSM103, with matching FXSM103 mesh. Extend the layer using the exact pair and
a distinct orange marker; retain world, visibility, identity and freshness checks.
The lead owns this small dependent reader/UI change and live verification.
No additional worker is needed; independent review remains required.

Exobyte validation: the installed application displayed seven exposed objects,
with five orange exobyte diamonds and two blue collectible diamonds. An orange
marker coincides with the nearby potential interaction actor and player position.
No game actions were sent. The user supplied the spawn-type identification;
independent user confirmation of the new orange marker has not been requested.
125 workspace and 88 headless tests, format, strict Clippy on Rust 1.96/1.95,
workspace and release builds pass. The new classifier test rejects the generic
definition name under any package other than the observed package.

Independent Codex review found no actionable regressions; its repeated workspace
tests, format, strict Clippy and diff checks passed. Authorized PR/CI/merge follow.

## Cached spawn locations

User reports markers disappear while scanning and requests cached locations.
- spawn_cache worker, gpt-6.1-sol: owns new src/spawn_cache.rs and application.rs,
  bounded session/area cache and application integration, synthetic lifecycle tests.
- Lead: native stable ownership comparison, maps/map_view cached projection and
  labels, module wiring, live verification, review, commits and authorized PR/merge.
No worker live reads or Git; no nested workers. Cache is in-memory, last-seen only.

User refinement: remove a cached location only after two consecutive complete
scans fail to detect it. Partial/interrupted scans do not count; a new detection
resets the miss count. Native worker owns completed-scan evidence in native.rs;
cache worker owns expiry tests and integration.

Cache implementation evidence: completed-scan snapshots are bounded and only
published after sample validation. Failed chunks retry without losing prior scan
progress; same-area streaming changes preserve traversal. The private live probe
completed four certified scans despite concurrent client allocations/name-table
changes. No game inputs were sent. Snapshots use shared ownership to avoid
repeated large copies in the session queue.

137 workspace and 100 headless tests passed, plus format, strict Clippy on Rust
1.96/1.95 and workspace/release builds. New tests cover retained partial/missing
observations, exactly two distinct missed scans, reappearance, repeated snapshots,
unknown-area gaps, paused/disabled views, session/context resets, cache bounds,
scan rollback/publication, and cached projection with unchanged live-player gates.
The local application is upgraded; live presentation and independent review follow.

Independent review found that a sweep completed after the sample-start timestamp
could be skipped indefinitely when each sample completes a whole scan. Fixed the
gate to compare completion with the current time and added the exact timestamp
ordering regression. Updated validation passes 138 workspace and 101 headless
tests, strict lint on both toolchains and builds. The installed window retains
the managed X11 contract and has the final build. The running client now reports
an ambiguous area; live cached-marker presentation/removal cannot be confirmed
in that state. Synthetic cache/projection tests cover it; the four completed live
reader scans above validate actual scan completion. No new user acceptance claimed.

The client subsequently resolved MLOC136. The installed map retained seven
cached markers during an actual missing-sample/name-table-change event and Pause.
Toggling the layer off/on while paused restored all seven without scanning; the
map-region pixel difference before/after the toggle cycle was exactly zero.
Reads were resumed. This resolves the earlier live-presentation limitation.

A second review found bounds could allow skipped actors to certify absence.
Both discovery bounds now mark the pass uncertain; a regression proves later
observations cannot make that limited pass authoritative. Updated tests: 139
workspace and 102 headless, with format, both strict lints and builds passing.

Final independent Codex review covered staged, unstaged and untracked files and
found no actionable regressions. Lead live evidence is recorded above.

## Map-focused presentation

The Map tab now reserves its remaining viewport for the canvas. Log is hidden by
default and contains reader status, experimental evidence and scan progress.
Map details is hidden by default and contains import/catalog setup, browsing,
retry, provenance, marker validation and calibration. Essential navigation and
ground-spawn toggle remain visible; no memory or cache semantics changed.

Validation: 141 workspace tests passed (three opt-in private asset tests remain
ignored), 102 headless tests passed, formatting, strict Clippy on Rust 1.96/1.95,
workspace/release builds and two managed-X11 startup/shutdown checks passed.
The application regression requires over 75% canvas area at 862x1048 and 1280x720
and identical canvas geometry with Log open/closed. Live DWM observation at
862x1048 shows approximately 86% canvas, the current map and player/spawn
markers. Log opens without shifting the map. Private screenshots remain under
ignored local-data; no game assets or personal observations are published.

Independent Codex review found no actionable regressions. A supplemental review
suggested preventing inherited scroll offsets; each tab now has its own scroll
state, so long Character/Diagnostics pages cannot shift the Map viewport. The
installed app was also checked with Map details open and closed. Both detail
windows preserve map geometry; user acceptance is not claimed for this UI change.

Final independent Codex review after scroll-state isolation found no actionable
regressions. The supplemental suggestion to restore experimental wording on the
main map is not applied: the user's explicit request is to hide that evidence;
confidence remains visible in Map details and the compact label reports live
availability, not verification. All 12 installer tests also passed.

## Ground-spawn false-positive cleanup

User-reported orange clutter exposed an unsupported assumption: the shared
FXSM103 effect definition does not establish an exo-material node. Bounded live
inventory found 33 matching effect actors and one explicit green collectible in
the current area. No distinguishing replicated mesh name was exposed. Discovery
now rejects shared effects and unverified event variants, accepting exact blue,
green and gold collectible definitions only with the expected Package outer.
Exo detection is unavailable until a specific discriminator is validated; the
user has been asked for a real nearby exo node for paired evidence. Existing cache
expiry is unchanged; restarting the installed app clears old false locations.

Validation: 140 workspace tests passed (3 opt-in private-asset tests ignored),
101 headless tests passed, format, strict lint on Rust 1.96/1.95, workspace and
release builds passed. The classifier regression covers the previously accepted
shared effect and rejects wrong-package and unproven variant definitions.

Independent review caught a renamed rejection message missing from the known
absence classifier. Fixed that mapping and covered it in sweep-completion tests,
so a rejected non-package actor cannot prevent two-scan expiry. All gates rerun.
The installed app's live map retained its background after the client changed
areas; the reader reports ambiguous streaming context and correctly hides live
markers. A retained positive pickup cannot be revalidated in that state. No new
user acceptance claimed; private captures/inventory remain ignored locally.

Final independent Codex review found no actionable regressions. The corrected
build is installed and running on Map; no false orange markers are retained.

## Repair current area without audio stream

Live bounded inspection identifies a current MGOT103_ALT_US world with sole
visible MGOT103_DESIGNERDATA and no audio signal, explaining the unresolved area.
Added an explicit alias guarded by exact WorldInfo/Level/World/Package ancestry,
observed name instances, generations, terminal ownership, resnapshot and designer
corroboration. Unknown aliases and audio conflicts retain rejection. Historical
cache tolerates temporarily unavailable chain evidence, while known identity
changes invalidate it. Last-known map status now makes retained backgrounds clear.

Validation: 144 workspace tests passed, 3 opt-in private-asset tests ignored;
104 headless tests passed. Format, strict lint on Rust 1.96/1.95, workspace and
release builds passed. New regressions cover aliases, ambiguity, wrong ancestor
contracts, fallback generation/cache gaps and retained-map status. Area context
is boxed to keep worker messages compact. The corrected build is installed.

Live installed validation: the app automatically loaded MGOT103, displayed
"Live location" and rendered the yellow player marker on the imported map.
The stale MLOC136 background is no longer shown. The actual managed X11 window
remains responsive; private screenshot is kept under ignored local-data. This is
lead-observed rendering/area evidence, not new user alignment acceptance.

Independent Codex review completed with no actionable regressions.

## Preserve zoom and follow on map load

All asset loads retain the in-session zoom instead of resetting manual map
selections to 1x. Successful current-generation images enable Follow and reset
pan for centering on the next valid player position. Initial Follow defaults on;
Fit and dragging still disable Follow explicitly, and ordinary polling does not
re-enable it. Obsolete completions cannot alter the view.

Validation: 145 workspace tests passed (3 opt-in private-asset tests ignored),
104 headless tests passed, formatting, strict Clippy on Rust 1.96/1.95 and
workspace/release builds passed. A loader-result regression covers automatic and
manual selections, zoom adjustments during loading, stale results, and manual
Follow overrides after load. The updated application is installed.

Live installed validation on Fedora/DWM: increased zoom three steps, disabled
Follow, and used Retry current map. The reloaded map retained the enlarged scale,
Follow was checked again, and the live player marker was centered. Private
before/after captures remain under ignored local-data; no game input was used.

Independent Codex review completed without actionable findings.

## Restore exo-material using owned crafting effect

User provided a confirmed nearby exo-material node. Bounded lead inspection
resolved actor AllComponents -> owned ParticleSystemComponent -> ParticleSystem
FXGEN109_FX_BAUBLE_CRAFTING -> Package DFXGEN109. Both asset instances are zero;
package outer is null. The reflected array inner is ComponentProperty, dimension
1, element size 8, outer equal to AllComponents and property class ActorComponent.
A current-area inventory found two actors with this owned effect, including the
confirmed nearby node. Generic FXSM103 alone remains excluded.

Implemented bounded component inspection with schema, owner, template/package,
instance, class generation and membership checks, repeated before publication.
Stable missing effects count as ordinary exclusions; read errors, oversized
arrays or changing evidence cannot certify a complete absence scan. Tooltip
calls orange markers Exo-material. Existing two-scan cache rules remain intact.

Validation: 148 workspace tests pass (3 opt-in private-asset tests ignored),
107 headless tests pass, formatting, strict lint on Rust 1.96/1.95 and workspace/
release builds pass. Tests reject wrong owners/assets/packages/instances and
cover array bounds, proof mutations and known-absence classification.

Live installed validation shows an orange exo-material diamond beside the yellow
player marker, plus a second matching node. A release-built bounded reader check
completed two authoritative sweeps, each containing two exo nodes. An initial
unoptimized diagnostic could not complete within the optional scan budget; this
was a diagnostic-build artifact, not evidence of a release scan-completion defect.
Independent Codex review found no actionable defects. Private captures and
inspection output remain ignored locally. Quantitative all-node acceptance is
not claimed from this one confirmed example.

Scan performance investigation (no performance changes): a release reader at a
250 ms start cadence completed sweeps at 10.47 s and 20.25 s (9.78 s for the
second sweep), averaging approximately 98-100 ms per sample. Each timing sweep
reported one exo node; counts differ from the earlier live capture as client
objects change. The 4096-slot step cap and repeated process identity/mapping
parses are the main improvement candidates. Bounded scatter proof validation
and allocation-light metadata parsing should be evaluated before increasing
work per step; preserve deadlines, identity checks and uncertainty semantics.

## Faster player discovery and metadata parsing

User requests faster player detection. Bounded worker player_detection_review
(gpt-6.1-sol) owns process.rs allocation reductions and discovery.rs substring
matching/parity tests; lead owns integration, dependencies, live measurements,
validation, documentation and publication. No worker live reads or nested workers.

Replaced byte-window name matching with memchr substring search, preserving
cross-chunk matches, overlaps, encoding order, deduplication and the occurrence
cap. Process stat parsing selects its needed field without collecting all fields;
map parsing uses a fixed five-field array instead of allocating per mapping.
All identity, mapping, cancellation, ownership and area validation gates remain.
The initial name search still finds string occurrences, not proven player identity.

Acceptance: parity with original matching across synthetic chunk sizes and edge
cases; parser boundary/error compatibility; full local gates, release timing,
installed live sampling and independent review. An ownership scatter experiment
was removed after it failed to improve the live baseline. Polling cadence remains
250 ms; no claim of faster screen refresh or relaxed checks.

Evidence: 151 workspace tests pass (3 opt-in private-asset checks ignored), 110
headless tests pass, strict Clippy on Rust 1.96/1.95, formatting and workspace/
release builds pass. All 12 installer tests and both nested-X managed startup/
relaunch checks pass. A final paired release test with ground spawns off produced
39/39 valid warmed samples for each build: median 10.76 ms before, 9.47 ms after;
first samples 338.24/319.28 ms. Earlier timings varied with live context, so no
larger speedup or universal latency guarantee is claimed. The 250 ms polling
cadence is unchanged. Private benchmark/probe data stays outside Git.
Installed validation: fresh controlled-pawn resource samples displayed, and the
optimized name search completed its full 64 MiB bounded batch without error
(no name occurrences in that batch). The app was returned to Map afterward.
This does not claim automatic character-name detection or identity proof.
Lead reproduced the synthetic substring benchmark (eight 64 MiB scans): old
window matching 550.98 ms, optimized finder 13.72 ms, both eight hits. This
approximately 40x local matching improvement excludes remote reads, metadata
checks and decoding; it is not an end-to-end detection-speed claim. Independent
Codex review found no actionable regressions in the final implementation.

## Character On Duty category filter

Solo, Duo, Group and Raid share the same completion and remaining-point rules.
The three additional catalogs cover 14 Duo, 30 four-player Group and 18 Raid
mission entries. Verified 199 distinct IDs, names, rewards and requirements
against the public ToonData catalog. Shared IDs count once per category summary.
Coverage remains partial. Headless UI tests exercise category selection and
preservation of existing filters. Live game validation remains outstanding.

## Character solo-feat checklist

Solo missions now rank by confirmed incomplete feat points, highest first.
Completed and unknown statuses add no points. Search and Show done preserve
mission totals. Normal entry CR and name break ties.
Workers: solo_feat_catalog (catalog/source research), feat_api_research (completion
client), player_detection_review (model/view), all gpt-6.1-sol. Lead owns wiring,
background lifecycle, dependency/contracts, live operator, review and publication.

Acceptance includes highest remaining points first, completed toggle,
faction filtering where known, unknown status for missing IDs/data, cancellation
and stale-result rejection on character changes, full bounded Census pagination,
and visible catalog gaps. Public sources currently expose incomplete feat/ID
coverage; comprehensive current-game acceptance remains blocked until gaps are
resolved. No personal snapshots or raw research are included in published data.

Source audit delivered 40 current Normal-entry solo missions, 171 documented
mission-feat entries and 25 public/archived exact-ID mappings with provenance.
Nekron's Lair and Summit of Sorrow have no published feat lists in retrieved
sources; all other mission coverage remains partial. The public ToonData catalog
and bounded metadata research did not resolve remaining IDs. Unmapped feats stay
unknown and visible. Removed unrelated exploration/open-world feats and reconciled
mission/faction aliases rather than treating string matches as sufficient proof.

Implementation uses one bounded background completion worker, complete Census
pagination, cancellation and generation-based stale-result rejection. Refresh or
character changes clear previous completion evidence; errors never turn unknown
into incomplete. Character details remain accessible, while experimental resource
and name-scan information moved to Log. No game memory or map behavior changed.

Validation: 164 workspace tests pass (3 opt-in private-asset checks ignored),
121 headless tests pass, formatting, strict Clippy on Rust 1.96/1.95 and workspace/
release builds pass. All 12 installer tests and both managed-X11 startup/relaunch
checks pass. The installed app fetched the selected character and a complete
Census completion set. Searching a known completed Catwoman feat showed no row
with the default filter; enabling Show completed displayed its completed label
and 10-point reward. Restored hidden-completed/default search afterward. Initial
API timeout recovered on explicit retry; unavailable completion remained unknown.
Private captures and personal responses remain ignored. Comprehensive all-feat
coverage is explicitly not achieved; the remaining blocker is missing reliable
public feat definitions/IDs, not a hidden claim of incompletion.

Independent review caught hidden connection errors on Character after the layout
change. Restored connection progress/failure feedback beside the controls and
added a rendered-text regression. Updated gates pass: 165 workspace tests, 121
headless tests (unchanged core), both strict lints and workspace/release builds.
Final independent review follows the fix; source coverage remains partial.
Final independent Codex review found no actionable regressions after the feedback
fix. Lead-installed validation confirms the final build loads completion data and
retains the default hidden-completed filter; review did not independently verify
live Census data or source accuracy. The published milestone is the usable partial
checklist, not acceptance of the requested exhaustive all-solo feat catalog.

## Live feat completion fallback (2026-10-16)

Implemented read-only native feat completion and client definition decoding for
the exact supported build. Live discovery established the native manager entity
matches the controlled pawn. The native completed-ID set exactly matched a fresh
Census result. Two user-supplied positive/negative examples independently matched
the decoded title, reward and character-completion value. Personal observations,
addresses, archive bytes and probes remain ignored local data.

The bounded parser validates indexed trees, owner identity, serialized IDs, the
archive type, linked-block lengths and stable rereads. Unknown serialized variants
are omitted, never inferred incomplete. UI joins only unique exact title/reward
matches or consistent sourced IDs and keeps live current-character completion
separate from API references. Account completion does not set character completion.
Live reads run serially on the existing session worker while Character is visible;
Map does not schedule periodic feat scans. Source freshness and catalog coverage
remain explicit. Remaining catalog gaps and ambiguous matches are not resolved.

The first full live scan exceeded its two-second limit; consolidated cache-node
reads retained masked structural rechecks and reduced the measured scan to about
1.4 seconds on this workstation. The live fallback resolved both user examples.
Synthetic codec, malformed-data, mutation, source-separation and filtering checks
are implemented. Final application/UI validation, complete gates and independent
review are being completed before publication.

Final local gates pass: 178 workspace tests (3 opt-in private-asset checks ignored),
133 headless tests, strict Clippy on Rust 1.96 and 1.95, formatting, workspace and
release builds, 12 installer checks and both managed-X11 smoke launches. Installed
live validation shows the user-confirmed incomplete example and hides the completed
example by default; Show completed reveals its completed state and point reward.
Restored default filters after inspection. The session still has unresolved
catalog entries; the application reports them explicitly. Independent review is
pending; no complete-catalog or all-build acceptance claim is made.

Independent review found synchronous feat scans could expire the enclosing
one-second physics sample. Fixed with cooperative fresh physics reads during the
optional scan and a new physics read afterward, using the same session worker.
No old coordinates are retimestamped. A live scan took 1.56 seconds and emitted
six progress samples, with a maximum observed gap of 0.36 seconds and a final
physics age below 4 ms. Added a session regression for fresh progress preserving
location generation. Full affected gates and independent review are repeated.

After the timing fix, 179 workspace and 134 headless tests pass, along with both
strict lint versions, formatting, builds and both X11 smoke launches. The final
independent Codex review found no actionable regressions across tracked changes
and new modules. Lead live validation covers installed behavior; the reviewer did
not independently operate the game. The installed final build retains the verified
states and default filtering across refreshes.

### Feat cache follow-up (2026-10-16)

Added a bounded cache owned by the existing PID/build-bound native reader. It
retains decoded definitions and proven character completions across tab switches.
Confirmed completions never downgrade for the same owner. Unchanged completed
rows and serialized definition payloads are not reread; active rows and cheap
owner/archive/tree signatures remain validated. New completion trees are read and
unioned with proven facts. Unsupported definition IDs are remembered to avoid
repeated failed decoding. Cache changes publish only after stable rechecks; owner
changes rebuild it and a shrinking completed tree fails closed. No native pointer
or personal completion data is persisted across reconnects/app restarts.

The gpt-6.1-sol parser worker added six synthetic cache regressions covering hot
read avoidance, new completions, monotonic status, source/owner invalidation and
failed-refresh rollback. Lead integrated the cache and measured the same live
character at 1.52 seconds cold and 0.59 seconds warm (61% lower elapsed time),
with identical catalog statuses and all confirmed completions retained across a
tab toggle. Both user-confirmed example states remained correct.

Local gates: 185 workspace tests pass (3 opt-in private asset checks ignored),
140 headless tests, strict Clippy on Rust 1.96 and 1.95, formatting, workspace and
release builds, and 12 installer checks. Managed-X11 smoke, installed UI and
independent review are being finalized before updating PR #17.

Both managed-X11 smoke launches pass. Installed live UI retains the expected
24 completed / 106 incomplete / 38 unknown catalog status counts and default
filtering. Independent Codex review completed with no actionable regressions.

## Stable character checklist (2026-10-16)

User observed the checklist alternating between live and API counts during
refreshes. Retained feat knowledge now lives independently of expiring physics
samples. Same-owner successful snapshots merge observations and preserve confirmed
completions and omitted rows; transient errors and missing snapshots leave the
list intact. Known native owner changes and explicit session invalidation clear
it. The UI uses retained knowledge with its last successful read age.

The selected cached API faction filters both completion sources consistently,
explicitly labeled as an API reference rather than verified live identity.
Same-character reference refresh keeps existing details while pending/failed.
API feat refresh likewise retains previous results and unions confirmed IDs;
selection changes clear those API results and reject stale replies.

Worker player_detection_review (gpt-6.1-sol) owned faction filtering and API
completion retention with regression tests. Lead owned session/view integration.
Local gates: 192 workspace tests pass (3 opt-in private-asset tests ignored),
147 headless tests, formatting, strict Clippy on Rust 1.96/1.95 and debug/release
builds. Final installed UI checks and independent review follow before publication.

Installed live evidence retained 106 incomplete / 24 completed / 11 unknown with
the cached Villain faction across refreshes, including a rejected mutable memory
snapshot. Removed the conditional scan-error row that shifted the list; read age
remains visible. All 12 installer checks and both X11 smoke launches pass.

Independent review identified a native entity-binding change that can happen
without changing Unreal ownership objects, plus hidden API refresh failure status.
Propagated the independently checked native binding so retained knowledge clears
before replacement scans, added a regression, and made API status occupy a stable
line whether details are retained or not. Repeating affected gates and review.

Re-review found the full physics ownership comparison also includes ordinary
streaming-context changes. Feat retention now uses character object/class identity
plus the independently read native entity binding; map ownership rules remain
unchanged. Expanded the gap regression with a streaming change. All affected
gates pass: 193 workspace / 148 headless tests, both strict lint versions, format
and builds. Final independent re-review follows.

Final independent Codex review found no actionable regressions. The installed
final binary matches the release build; lead live UI validation shows the stable
Villain-filtered list and read-age/status lines. Private screenshots retained
locally. The independent reviewer did not operate the game.

## Resolve remaining completion unknowns (2026-10-16)

Investigated the 11 unknown catalog entries visible for the connected Villain.
Four failed exact matching due to trailing whitespace in client titles; two had
identical title/reward pairs in solos and duos, distinguished by exact mission
requirements. Three catalog mismatches were a conflicting public Fun Times ID,
the Constantine Shmonstantine spelling, and the At Arm's Length reward (10).
Two Gotham Sewers entries are explicitly Hero-only in published mission sources;
corrected faction metadata rather than inventing completion. Minimal correction
provenance is in docs/feat-catalog-corrections.md; personal snapshots remain local.

Worker player_detection_review (gpt-6.1-sol) implemented trimmed exact matching and
unique exact-description disambiguation with synthetic ambiguity, reward and ID
regressions. Lead reconciled catalog data and performed serial read-only live
validation: 26 completed / 113 incomplete / 0 unknown applicable catalog rows,
with cold and cached snapshots agreeing. The current snapshot reflects new
completions since earlier observations; no statuses are hardcoded.

195 workspace tests pass (3 opt-in private-asset checks ignored), 150 headless
tests, both strict lint versions, formatting, debug/release builds and 12 installer
checks. Installed build and managed-X11 smoke validation are finishing before
independent review/publication. This resolves current applicable catalog unknowns,
not missing mission catalogs, other characters/factions or unsupported builds.

Both managed-X11 smoke launches and installer checks pass. Final independent
Codex review found no actionable regressions. Lead verified the actual live
reader/model results above; the reviewer did not independently verify live data
or external sources. The updated application is installed. Window capture on the
current monitor returned blank, so no new rendered-UI screenshot acceptance is
claimed; this change alters catalog/matching only, with live model and existing
view tests providing evidence.

## Persist faction on ordinary launch (2026-10-16)

User still saw Hero feats after connecting through the normal launcher. Installed
bytes already matched the prior build, but two app copies were open. The ordinary
launcher supplied no API reference, and connect also discarded any previously
loaded reference, removing the faction filter.

Added an explicit saved All/Hero/Villain filter. Newly observed API character IDs
seed the filter from their alignment; users can override it, and ordinary launches
restore it without saving personal character data. Connecting preserves the
independent API reference while clearing native session knowledge. Faction remains
a labeled selection, not proof of live identity. Save writes only this immediate
preference and preserves other pending/saved settings.

Worker player_detection_review (gpt-6.1-sol) owned model/view filtering and tests;
lead owned settings, API lifecycle, integration and installed restart validation.
199 workspace tests pass (3 opt-in private-asset checks ignored), 153 headless
tests, formatting, both strict lint versions, builds and installer checks. Closed
both old app copies, upgraded the local install, confirmed API lookup saves Villain,
and relaunched with process connection only for normal-launch validation.

Installed ordinary process-only launch restored Villain with no API reference and
showed 113 incomplete / 26 completed / 0 unknown. Captured private UI evidence and
confirmed only one app copy remains. Independent review found the existing reset
preferences handler did not reset the new visible selector; synchronized it and
reran affected tests, lint and builds before re-review.

Final independent Codex review found no actionable regressions. Final updated
binary installed and process-only launch restored; all required local gates pass.

## Broker tab (2026-10-16, implemented and locally validated)

- [x] Clarify comparison target: existing broker listings.
- [x] Verify public API collection discovery and sibling API routes: no verified
  Broker listings/prices; equipped item references are not market data.
- [x] Pair live My Wares screenshot with bounded cache read: all ten visible prices
  and seller ownership match. Search comparison matches seven visible results,
  including the owned listing and six competing listings for the same item ID.
- [x] Complete bounded parser and mutation/corruption regressions.
- [x] Resolve item names without personal hardcoded fixtures.
- [x] Add session-bound retention, comparison model and Broker tab.
- [x] Verify installed UI, lifecycle, tests/lint/build and independent review.

Evidence remains private in ignored local-data. Quantity semantics, durable query
mode and whole-market coverage remain unproven. The active response cache is shared
by My Wares and Browse; ownership must not be inferred from current query alone.

Installed live UI retained all ten owned listings while switching to the searched
item and showed the matching competing total and difference. Read ages continue
to advance rather than resetting on cache reads. The first response after attach
is treated as a baseline; only a later user-driven query populates the session.
The initial full gates passed (216 workspace, 163 headless, both strict Clippy
versions, builds, 12 installer tests, managed-X11 startup/relaunch). Independent
review identified late-loaded names discarded for repeated tokens; added bounded
name-only enrichment preserving timestamps with an expiry/mismatch regression.
Affected gates and independent re-review are in progress.

The late-name regression is fixed without renewing prices or reviving expired
rows. Final workspace tests: 217 passed, 3 private-asset checks ignored; both strict
Clippy versions and release build pass. Independent Codex re-review found no
actionable bugs. Final binary is installed; the already-open validated Broker
window retains its session observations and uses the final cache fix next launch.
Publication and remote CI are tracked in PR #21.

## Broker Update prices (2026-10-16, active)

- [x] User confirmed normal Broker controls and a button-triggered workflow.
- [x] Bounded sequential queue, correlation, cancellation and timeout tests.
- [ ] Process-bound supported-layout desktop adapter.
- [ ] Update prices, progress, Cancel and partial-price result integration.
- [ ] Live full-queue validation, gates, independent review and publication.

The queue, button/progress/Cancel and desktop adapter are integrated. User further
requested disabling Usable by me; preparation now recognizes checked/off pixels,
only toggles a positively checked box and verifies off before searches.
Independent initial review identified pointer interference and an old Browse
response baseline. Added exact pointer guards plus direct XTEST button pairs and
a post-preparation response baseline. 232 workspace tests and both strict Clippy
versions pass; headless tests, builds, installer checks and managed-X11 startup
pass. Live button validation and re-review remain pending.

Live prototype loaded the ten owned listings and queued seven distinct item groups.
The first run stopped at zero searches because Usable by me remained checked after
the synthetic click; no price scan acceptance is claimed. Cursor capture also
prevented reliable operator access to the companion. User then explicitly switched
to injection. Halted the prototype application; normal-controls work remains local
and unaccepted. Offline research must establish ABI/thread/argument/lifetime
contracts before the injection path can be implemented or tested.

Offline injection investigation completed without loading code or writing game
memory. The previously identified searchAuctions address is a branch inside the
GFx dispatcher, not a callable entry point. Static analysis mapped request fields
and found a smaller searchItem path, but query enum meanings, native GFx ownership,
UI-thread scheduling, helper loading and shutdown are not proven. A Windows Rust
helper toolchain is also not installed. Injection remains blocked on these
contracts; no automatic price update is accepted or ready for publication.
Transport-independent queue committed as 80140bb with five synthetic tests passing.
The failed desktop prototype remains local for reference, not release acceptance.

Restored the installed companion from merged commit ea56b27 after a successful
release build. The unsupported automatic-input prototype is no longer installed.

## Broker price hotkey (in progress)

Implemented selection of observed competing item/quantity groups, editable price,
one-shot 60-second arming and cancellation. Keyboard worker observes Ctrl+Alt+P
without pointer movement or a global grab, waits for release, validates process
and focus, then types digits without Enter. Full validation and live field
acceptance remain pending. Automatic search and injection remain unfinished.

Hotkey validation: 229 workspace tests pass (four opt-in checks ignored), 168
headless tests, both strict Clippy versions (1.96/1.95), workspace/release builds,
12 installer tests and two managed-X11 startup/relaunch checks pass. The opt-in
Xvfb typing check was run separately and passed exact digit press/release events
with no mouse/Enter events. Review found effective locked/latched modifiers could
change digit output; fixed with effective modifier validation and verified held
Shift/released Caps Lock rejection on the private X server. Re-review found no
remaining actionable issues. Installed the updated build and relaunched the
companion. Live replacement in the game's price widget is still unverified; no
listing is submitted by this feature and no release acceptance is claimed yet.

## Broker search then price fill (in progress)

User superseded direct price entry: first hotkey searches the selected name from
Browse; fresh response supplies lowest matching total minus $1; second hotkey
fills that amount on My Wares, without Enter or a second subtraction. Selection
now includes owned items without requiring a competing observation beforehand.
No cached response may complete a new search. Full gates/review/live acceptance
are pending. The earlier direct-price flow is superseded.

Validation: 232 workspace tests pass (four opt-in checks ignored); all six
keyboard tests pass when run on a private Xvfb server, including exact search
selection/text/Return and price selection/digits without Return. Independent review
found an earlier in-flight response could satisfy the price wait. Added a fresh
matched baseline handshake before Return using the existing reader, followed by
exact next-token/post-completion matching and a regression. Final review found no
further actionable findings. Final build/install checks are in progress; actual
in-game search, clipboard and price-widget behavior remain unverified.

Final strict Clippy checks pass on Rust 1.96 and 1.95; workspace and release
builds pass. Both managed-X11 startup/relaunch checks pass. Reused unchanged
headless and installer evidence from the preceding hotkey implementation. Updated
local install and relaunched the single companion. Live game acceptance remains
pending, so no PR publication/merge acceptance is claimed for this workflow.

## Automatic selected item (in progress)

Removed manual arm/selection controls. Native research did not establish selected
item fields, so the supported-layout fallback uses explicit screen evidence.
Offline screenshot recognition matched the prior selection; three live OCR reads
matched the user-changed selection. Personal names/screenshots remain ignored.
Two consecutive names are required; a selection change clears prepared prices.
Neither current hotkey action sends Return. Initial native Broker context is now
published for correlation, while BrokerView suppresses baseline listings.

Review fixes cover cancelled unfinished name workers, OCR restart, consecutive
selection evidence, fresh memory and filter-token correlation. Market rows must
have a single unambiguous item/quantity and quantity candidate one; selected
inventory quantity remains unverified and is explicitly a single-item workflow.
Installed Tesseract/English OCR runtime on this host. Live name recognition passes;
full automatic paste/search/price field acceptance remains pending.

Final validation: 240 workspace tests pass (four opt-in checks ignored), 168
headless tests, both strict Clippy versions, workspace/release builds, focused
Broker regressions and all six isolated Xvfb keyboard tests pass. Managed-X11
startup and relaunch both show normal windows. Reused unchanged installer tests.
Final independent review found no further actionable issues after filter token
floor and OCR recovery fixes. The shared filter position is verified in both
supported Broker panels. Updated the local install and relaunched the companion.
Live recognition of the user's changed item succeeded on three consecutive reads.
End-to-end field pasting/search/price verification remains a user live acceptance
gate; no automatic transaction or injection occurred.

## Hotkey readiness repair

User reported no hotkey response. Live thread inspection showed Broker OCR and
keyboard workers disappearing/restarting during ordinary sampling. Application
lifecycle incorrectly tied Broker controls to transient one-second physics
observations; it now retains them across missing physics/binding samples, clears
on a proven owner or build/session change, and gates input with Broker's own
five-second freshness (OCR remains three seconds). Pause/disconnect/tab exit
still cancel. Added a regression for missing-physics routing.

The workstation's Num Lock was on, which the old modifier guard rejected. Worker
hotkey_failure_review (gpt-6.1-sol) added dedicated-mapping Num Lock support while
retaining all held-key and other effective-modifier checks. Seven isolated Xvfb
keyboard tests pass, including mixed-case text and digits with Num Lock on and
ambiguous modifier rejection. Added Listening/Detected events for visible feedback.
All 242 workspace tests pass (four opt-in checks ignored), strict Clippy on both
toolchains and release build pass. Independent review found no blocking regression.
Installed and relaunched the fix; physical game hotkey acceptance is still pending.
A bounded diagnostic observed only Ctrl/Alt/P states, with no unrelated keystrokes
recorded. No physical chord was captured during that diagnostic window.

## October 20 client update and universal Broker hotkey (active)

User authorizes restoring map reads after the game update and keeping the Broker
hotkey available across companion tabs. Lead owns build-profile investigation,
read-only live evidence, integration, documentation, local commits and validation.
Worker universal_broker_hotkey (gpt-6.1-sol) owns src/application.rs and
src/broker_view.rs only: move Broker polling/control lifecycle out of tab rendering,
keep one existing reader/listener across tabs, preserve pause/disconnect/session,
freshness and game-focus guards, and add focused synthetic regressions. Existing
session/native interfaces stay unchanged; request shared changes through lead.
Worker must not operate the live desktop/game or commit. Deliver reviewed changes
and test evidence, then stop. Lead runs integrated checks after worker completion.

Worker ownership extension: src/broker_price.rs is also assigned to
universal_broker_hotkey because its private tick currently runs inside UI drawing.
Expose a background poll entry point for existing control state; preserve action
contracts and keep presentation separate. Lead does not edit these three files.

User refinement: outside Broker tab run only the shortcut listener; activate
screen/listing work on a press and return idle after bounded work. Supersedes
always-on monitoring above. Worker also owns src/broker_hotkey.rs for detection-only
and already-triggered guarded input paths. A queued press expires promptly; pending
manual search response remains bounded by its existing 120-second limit. Keep
prepared price without background OCR/listing reads until the next press.

Worker update_review (gpt-6.1-sol), read-only independent review: inspect the final
map-profile/object-table changes and then the on-demand hotkey changes once lead
signals they are ready. No file ownership or live reads/desktop operation. Check
exact-build rejection, bounded memory, tab/session lifecycle, idle-work guarantees,
input freshness and failure paths; report actionable findings with file/line
references. Stop after review; no edits, commits, or nested workers.

Completed local implementation and installation (2026-10-20): map-profile commit
`dedaeda` restores the exact updated build after read-only schema, area, position
and Broker-binding validation. Expanded only reserved object-table capacity;
populated-entry and scan budgets stay bounded. MHQS104 map import passed with the
new profile. Installed UI then automatically selected MPYR0242 after the user's
area change and displayed the live player marker plus ground-spawn markers.

On-demand Broker controls use a detection-only listener outside Broker. Released
press timestamps expire after five seconds and are consumed once; OCR/listing
reads start only for an active request or pending manual search, then stop. A
prepared price remains idle until another press. Session/owner/pause/freshness,
focus and per-stroke input guards remain. No automatic transaction was added.
Worker focused checks passed; independent update_review found no actionable
issues, including the final timestamp/replay changes.

Final gates: 247 workspace tests passed (4 opt-in checks ignored), 169 headless
tests passed, formatting and strict all-target Clippy passed on default Rust and
Rust 1.95.0, workspace/release builds passed, and all 12 installer tests passed.
All seven keyboard tests passed separately on private Xvfb, including the opt-in
input-event check. The first concurrent X11 smoke run lost its test display;
a separate rerun passed both normal-window startup/relaunch checks. Updated the
local install and relaunched one connected companion. Actual installed off-tab
thread inspection showed a shortcut listener and no OCR monitor. Private UI
capture confirms the restored map. End-to-end physical Broker shortcut/search/
price-field acceptance is still unverified; no publication or release performed.

## October 22 connection and reported update repair (active)

User requests updated offsets and automatic process detection/connection. Lead
owns read-only live build/profile diagnosis, integration, status, checks and commits.
Worker auto_connect (gpt-6.1-sol) owns src/session.rs, src/settings.rs and
src/application.rs: default startup discovery/connection for exactly one candidate,
bounded waiting when absent, ambiguity/build rejection and explicit disconnect
cancellation, using existing process/native interfaces. Add lifecycle regressions;
no desktop/game operations, commits or nested workers. Stop with focused evidence.

Worker connection_review (gpt-6.1-sol) independently reviews the automatic
connection diff and lifecycle regressions. Read-only ownership; no live game or
desktop operations, edits, commits or nested workers. Check startup queue ordering,
unsupported/ambiguous selection, cancellation, stale events and retry behavior;
report actionable findings and stop. Lead resolves findings and owns final gates.

Live diagnosis: executable remains the exact October 20 profile. Map/resources
and user movement resolve with existing offsets, but the feat archive vtable was
still the prior build's 0x1d94a68. Verified the current type-tree binding and PE
entries at 0x1d94a78; corrected this field only. Cold/warm live reads now decode
4,778 definitions. Added a wrong-type cache preservation regression. Worker
connection_review also reviews this change using lead evidence, without live reads.

Startup review found automatic attachment cancelling a pending API reference.
Worker fixed it by retaining the initial generation/token and pending work for
first automatic attachment only; explicit session changes still invalidate. A
synthetic delayed-reference regression passes. Integrated gates are in progress.

Final validation: 254 workspace tests passed (4 existing opt-in checks ignored),
176 headless tests passed, strict all-target Clippy passed on Rust 1.96 and 1.95,
formatting, workspace/release builds and 12 installer checks passed. Both managed
X11 startup/relaunch checks passed. Independent connection_review found no further
actionable findings after the API fix and feat offset review.

Updated the local installation and launched without a PID argument. The installed
app automatically selected the running game and displayed live feat completion
with zero unknown applicable entries. Only one companion remains running. Private
UI captures stay ignored. No new full map-calibration, Broker hotkey, transaction
or release/publication acceptance is claimed.

Final installed map observation followed a live area transition from Gotham to
an indoor overview and rendered the current yellow player marker. Temporary
last-known status cleared after fresh matching context arrived; no map offsets
needed changing. This is rendering/transition evidence, not new calibration proof.

## Audio-free MMET110 area repair (2026-10-22)

User requests fixing current area detection and committing all completed local
work to main. Lead owns src/native.rs, documentation, live validation, installation
and Git integration. Read-only evidence shows WorldInfo instance 2, PersistentLevel,
TheWorld and MMET110 Package (remaining instances 0), with sole visible
MMET110_DESIGNERDATA and no audio stream. Add only this observed audio-free
world contract, preserving exact Gotham alias rules, ambiguity rejection, chain
rereads and map freshness.

Worker area_review (gpt-6.1-sol) performs independent read-only review of native.rs
and tests after lead implementation. No edits, live reads, desktop operations,
commits or nested workers. Check cross-world confusion, FName instance bounds,
conflicting audio/designer evidence and ownership lifecycle. Report actionable
findings and stop; lead owns fixes and final checks.

Completed: repeated live samples resolve MMET110; private map import validates
1536x1536 artwork/profile. Installed app automatically connects and renders
Local area MMET110 / Live location with player and ground-spawn markers.
255 workspace tests pass (4 opt-in ignored), 177 headless tests pass, formatting,
strict Clippy on Rust 1.96/1.95, workspace/release builds, 12 installer tests and
both managed-X11 launches pass. Independent area_review found no actionable
findings. Installed binary matches the tested release. All current local commits
are being fast-forwarded onto local main as requested; no remote push requested.

## Wiki item capture (2026-10-25)

User authorizes extending the companion to fill missing wiki item names from
read-only character memory and explicitly send updates to the wiki. The lead
owns contracts, native/session/application wiring, wiki route/UI integration,
validation, documentation and commits. No new game input or unattended upload.
Scoped account tokens expire after 30 days, remain in companion memory only,
and authorize item-name publication, never article editing or moderation.

Worker wiki_memory (gpt-6.1-sol) owns src/broker_memory.rs only. Prerequisite:
existing exact-build item definition lookup. Expose ItemNames { player_name:
String, items: Vec<(u32,String)> } and item_names(base:usize, ids:&[u32], read:
impl FnMut(usize,usize)->Result<Vec<u8>,String>) -> Result<ItemNames,String>.
Bound <=50 unique nonzero IDs, prove manager/current entity/player name and
all traversed tree/string bytes unchanged; no Broker request/input dependency.
Synthetic tests cover missing IDs, mutation, bounds. Stop after focused tests;
no wiring, live reads, Git operations or nested workers.

Worker wiki_client (gpt-6.1-sol) owns new src/wiki_items.rs and src/wiki_view.rs
only. Contract: HTTPS fixed https://dcuo-wiki.com, bearer 64 lowercase hex token
entered masked and kept in memory. GET /api/overlay/items returns {character:
{id,name,worldId},items:[{itemId}]}; POST same path accepts {schemaVersion:1,
character,build:64hex,profile:"item-names-v1",capturedAt:unix seconds,items:
[{itemId,name}]}, returns {submitted,skipped} counts. Implement bounded timed
transport, capture/preview/send GUI; all network on background workers. Expose
WikiView::show(ui, view:&session::View, controller:&session::Controller), poll
inside show. Controller contract: capture_wiki_items(ids:Vec<u32>), View fields
wiki_items: Option<WikiCapture> and wiki_status:String; WikiCapture in wiki_items
contains player_name:String,items:Vec<(u32,String)>,build:String,captured_at:u64.
Capture is on demand through the existing session reader; clear previews on
process/character changes, require exact case-insensitive player name match to
linked wiki character and current API identity/world. No automatic send. Tests
cover validation and stale binding; stop with module tests. No shared files,
live reads, Git operations or nested workers.

Worker wiki_server (gpt-6.1-sol) owns wiki worker/overlay-items.mjs, migration
0007_overlay_items.sql, worker/item-evidence.mjs and tests/overlay-items.test.mjs
only. Implement createOverlayToken(env,user), revokeOverlayToken(env,user),
overlayItems(request,env) and submitOverlayItems(request,env). Hash tokens, bind
to linked profile, 30-day TTL, rotation/revocation, rate limits in lead routes.
GET contract above requires fresh <=24h saved equipment, returns only unresolved
unique IDs including augments. POST validates schema/profile/build/time, bounded
50 unique names, exact linked character/world and snapshot membership. Store as
pending evidence, retain structured capture provenance without raw memory;
never autoapprove. Existing screenshots remain; native evidence uses empty blob
and hasScreenshot false. Extend review listing with capture metadata and image
404 for no screenshot. Atomic profile/token guard and safe duplicate retries.
Stop after focused tests; no routes/UI, live services, Git or nested workers.

Acceptance: relevant Rust formatting/Clippy/tests and wiki validation/browser/
Cloudflare tests, dry-run worker budget, independent review, synthetic signed-in
account integration. Actual user token pairing remains a user action.

User correction: moderator approval is not required for companion captures.
Explicit Send publishes names globally with provenance and audit history; retain
the existing reviewed tooltip workflow separately. Capture/publish the 23 stable
loaded item names as repository source data, without personal session metadata.

Implemented: one on-demand read on the existing session worker, build/owner/name
proofs, scoped memory-only tokens and explicit preview/send. User correction makes
companion publication immediate and atomic with account-attributed history. Eight
server tests exercise authorization, duplicates, existing tooltip preservation,
competing mappings and complete transaction rollback. Repeated live reads resolved
23 of the 24 current unknown equipped IDs; only sanitized item definitions were
exported to the wiki repository. The unresolved definition stays unknown.

Current local evidence: 269 Rust workspace tests pass (4 existing opt-in checks
ignored), 189 headless tests, strict all-target Clippy, formatting and release
build pass. Installer's 12 checks pass. Exact-build live capture succeeded twice
with stable names; no account token or upload was performed from the live session.
This does not establish item-stat/icon extraction or a new full desktop/map/Broker
acceptance. Final direct-publication review and wiki deployment checks follow.

Final direct-publication gates passed: independent Codex reviews are clean for
both repositories, wiki unit/browser/Cloudflare suites pass (204/37/24), worker
bundle and asset budgets pass, and the initial companion main CI passed. The
wiki database migration is applied and wiki main 04efc2e is deploying. Installed
companion matches its tested release. Empty loaded-definition captures now give
an actionable inventory/retry message. Account token creation is a normal user
setup step; no account token was created by the development agent.

## Wiki capture onboarding repair (2026-10-26)

User reports Capture and Send remain disabled after entering the token. Current
WikiView gates even account fetch on an independent dcuo.bot API reference and
requires a separate manual refresh. Fix token onboarding without weakening the
actual capture's exact-build, live owner, memory-name and wiki snapshot guards.
The authenticated wiki response supplies character/world; no second reference
lookup is required for this contribution flow. Fetch may run without the game;
capture/send require fresh selected-session memory. Keep fetched account items
across game sampling gaps while clearing capture requests/previews on owner loss.

Worker wiki_client (existing gpt-6.1-sol) owns src/wiki_view.rs only. Implement
valid-token auto-fetch once (trim pasted outer whitespace; bound input), manual
retry, token-epoch network result rejection, no API-reference prerequisite, and
explicit per-button readiness/reasons. Bind capture/preview to current fresh
pid/start/build/entity, exact requested IDs and captured player name as before.
Separate account fetch state from game binding; invalidate previews on session
loss but retain account target. No automatic publication. Network stays bounded,
off GUI thread, one worker at a time. Receipt of already-sent data can be shown
if game disconnected, but reject stale-token results. Add offline regression
coverage for token-only fetch, no-reference capture, game gaps, stale tokens,
wrong-character/empty captures, busy/capture/preview sequencing. No real tokens,
live game/UI, shared modules, Git operations or nested workers. Stop after tests
and report helpers/behavior. Lead owns docs, integration, validation, install,
independent review and publication.

Repair validated: valid-token auto-fetch and no-reference capture/send pass nine
offline lifecycle tests. All 276 workspace tests pass (4 existing opt-in checks
ignored), formatting and strict all-target Clippy pass on stable/Rust 1.95,
release build and 12 installer checks pass. Independent Codex review found no
actionable defects. A bounded live probe confirms the running game's supported
build, fresh native sample and character binding; no real token was inspected,
logged, transmitted by the agent or saved. Install the correction without
restarting the current application, so its memory-only token is not silently lost.

## Complete equipped item data (2026-10-26)

User requires icons and substantive item details on the character sheet, beyond
names. Lead owns live read-only field investigation, shared contracts, wiring,
account/runtime provenance, integration, validation, installation and publication.
Do not infer item stats or icons from names, publish raw memory, or mix character-
specific scaled stats into a global item definition. Enrich existing known IDs,
not just unknown names; preserve working names and capture history.

Worker item_asset_research (gpt-6.1-sol) is offline research only. Read map_import.rs
and installed CookedPC UI packages under /home/titus/.local/share/Steam/steamapps/common/DC Universe Online/UNREAL3/DCGAME/COOKEDPC.
Find item-icon resource formats, remap/cache decoding and a bounded reusable Rust
interface. May inspect local-data notes and installed asset/package metadata; no
live memory/game/UI, code edits, full-game exports, Git operations or nested workers.
Report concrete paths/schema and safe next implementation files, then stop.

Worker item_schema_research (gpt-6.1-sol) is offline binary research only. Inspect
exact supported DCGAME.EXE at /home/titus/.local/share/Steam/steamapps/common/DC Universe Online/UNREAL3/BINARIES/WIN64/DCGAME.EXE,
existing local-data/broker-static-notes.txt and broker_memory.rs. Derive item
serialization/tooltip fields (description, icon reference, type, rarity, level,
style, stat arrays) from targeted static code/schema, with exact evidence and
bounds; distinguish definitions from per-character item instances. Never guess
field meanings from adjacent values. No live reads, game/UI, code edits, dumps in
Git, publication or nested workers. Private scratch may stay under local-data.
Report evidence and proposed bounded parser contract, then stop.

Worker item_catalog_research (gpt-6.1-sol) owns offline read-only analysis of the
wiki catalog/source articles and existing item identity/art indexes. Determine
which current equipped item IDs already have substantive sourced details/art,
including missed explicit icon labels for artifacts/consumables. Use exact title
or source ID matches, no arbitrary style/art guesses or placeholders. No edits,
live game, external publication or nested workers. Report reliable structured
fields and existing content paths; lead defines the shared data contract.

Implementation assignments after offline schema discovery:
- item_asset_research owns new src/item_icons.rs and narrow pub(crate) visibility
  in map_import.rs only. Resolve exact native icon references through proven GFX
  linkage; return bounded PNG. No guessed index mappings. Lead wires module.
- item_schema_research owns broker_memory.rs, native.rs, wiki_items.rs and
  wiki_view.rs rich definition capture/transport integration. Shared v2 contract:
  schemaVersion 2, profile item-details-v1; each item {itemId,name,details}, details
  has optional description, style, iconResource, requiredLevel,
  requiredCombatRating, qualityId, categoryId. Do not publish unresolved numeric
  stats or labels. All strings and fields have independent native provenance.
  Include known IDs in capture requests. Icon PNG transport integration by lead.
- item_catalog_research owns wiki src/scripts/equipment.ts, new component-scoped
  equipment detail styling, and scripts/build-equipment-art.mjs plus source
  enrichment script/data only. Render details returned by API and visible item
  names. Exact explicit item icons only; no gallery screenshot fallback. Lead
  owns worker API/storage/migrations, shared schemas, source publication and Git.

User expanded catalog publication scope: companion must create/update missing
items/artwork, beyond equipment. Lead authorizes item_schema_research worker to
own broker_memory.rs, native.rs, session.rs, wiki_items.rs and wiki_view.rs for
bounded loaded-definition catalog batches after rich capture integration.
Shared additional fields: WikiCapture.catalog bool and next_cursor u32;
Submission.scope String (equipment or catalog), equipped remains per-slot.
Server accepts catalog definition contributions by linked accounts without
requiring each definition to be equipped; still exact selected-character capture.
Cache enumeration uses loaded tree only, bounded 50-definition batches after
cursor, no loading/invoking game. Explicit capture/preview/publication actions.

Rich capture and catalog implementation validated. Native capture independently
corroborated all 35 occupied slots for the authorized live character, including
per-slot augment levels and weapon base stats matching the supplied screenshot.
Decoded exact artwork for 32 definitions (31 unique PNGs); startup libraries 101,
102 and 103 plus separate libraries were exercised without game input. Catalog
cursor probes read two disjoint loaded batches through the production reader.
No private snapshots, source packages, addresses or tokens are committed.

Validation: 305 workspace tests passed (6 opt-in checks ignored; the 2 installed
icon checks were run separately and passed), 202 headless tests passed serially,
formatting and all-target strict Clippy passed on stable and Rust 1.95, release
build/help and 12 installer tests passed. Initial headless parallel run exposed
pre-existing local transport-test port races; serial full run passed. Independent
Codex reviews identified partial-definition/payload/preview/description/effect
contract gaps, all corrected and regression-tested. Final independent review
reports no actionable findings, including equipment pagination/session guards.
Matching wiki checks: 220 unit / 39 browser / 25 Cloudflare pass. Installed updated binary
without restarting the current application or disturbing its memory-only token.
Publish main and verify the matching live wiki before reporting deployment done.

## Cross-platform 0.1 release (2026-10-26, active)

User authorizes Linux and Windows support and a first GitHub 0.1 release with
AppImage, RPM and Windows EXE installer. Lead owns Cargo/lib wiring, packaging,
CI/release workflows, docs, integration, validation and publication. Preserve
read-only memory, exact-build rejection, private assets and explicit wiki actions.
User selected GPL-3.0-only and will test the candidate installer on Windows.

Worker platform_reader (gpt-6.1-sol) owns process.rs, memory.rs and new platform
reader files only. Preserve public structs/functions and Linux semantics; implement
Windows discovery, PID creation-time identity, mapped PE metadata and bounded
ReadProcessMemory using read/query-only handles and VirtualQueryEx. No game writes,
privilege changes, live operations, Git or nested workers. Add synthetic tests and
Windows self-process validation. Stop at tested backend/report.
Worker platform_storage (gpt-6.1-sol) owns settings.rs, maps.rs, map_import.rs,
item_icons.rs and new storage helpers only. Implement Windows config/cache paths,
atomic replacement and bounded safe file handling without weakening Linux checks.
Keep shared APIs intact; gate Unix-only tests and add Windows checks. No live
operations, Git or nested workers. Stop with evidence and shared wiring requests.
Worker platform_desktop (gpt-6.1-sol) owns application.rs, broker_hotkey.rs,
broker_screen.rs, bin/companion.rs and bin/window_probe.rs plus desktop modules.
Native Windows normal window plus functioning guarded Broker shortcut/OCR if
feasible; preserve current APIs and Linux behavior. No silent no-op implementations.
Use Win32 read-only capture/focus/process guards and user-triggered input only.
No live game/desktop operations, Git or nested workers. Stop with tests/limitations.
Shared Win32 dependency: windows-sys 0.61 with features managed by lead. Request
needed features/module wiring instead of editing Cargo.toml or lib.rs.

Initial implementation: native Windows reader/storage/desktop backends compile
with strict Clippy; Linux has 307 passing workspace tests and 203 headless tests.
AppImage builds and passes two isolated X11 startup/relaunch checks. RPM installs,
runs --help and uninstalls successfully in a disposable Fedora 44 container.
Installer tests pass (12). User selected GPL-3.0-only and will test Windows.
Independent Codex review found Ubuntu Python 3.10 lacks tomllib and an idle
Windows hotkey foreground guard caused listener restart gaps. Pin Python 3.12
and separate idle identity checks from action foreground checks before re-review.

Follow-up validation fixed Windows settings read/save serialization and mapped-file
identity checks; isolated Wine settings (8) and reader (20) tests pass. Linux
workspace remains 307 passed / 6 opt-in ignored, with strict all-target Clippy
passing for Linux and Windows GNU. Second Codex review identified Windows-invalid
map-view test fixture paths; convert them to platform-absolute paths and run the
Windows-target tests before candidate CI. Native Windows and user live-game
acceptance remain pending; no final release has been published.

Candidate branch commits 05651cc and 8bd4eae were pushed. Full independent Codex
review reports no actionable findings. Windows GNU execution under isolated Wine
passes 303 library tests (7 opt-in ignored). First native Windows CI likewise
passes 303 library tests, then exposes an inherited nonblocking socket in the
headless delayed-response fixture; explicitly restore blocking mode with existing
timeouts. The isolated capture fixture now uses a visible painted window; exact
pixel assertions and Unicode input pass on fresh Wine/Xvfb desktops. These test
corrections require a new native candidate CI run. No live Windows game acceptance
or final release is claimed.

Native candidate deba480: Windows strict Clippy, 303 full library tests, 208
headless tests, optimized executable build and both isolated desktop tests pass.
NSIS successfully builds the installer. Its installed GUI startup fails on the
hosted runner's OpenGL 1.1 driver. Supply checksum-pinned Mesa 26.2.4 only in the
installed test directory, remove those test DLLs before uninstall, and repeat the
same launch/uninstall checks. Release payload retains the actual game machine's
graphics driver requirement. Latest Linux candidate builds, package smoke and
artifact upload are green; the CI-built RPM also installs/runs/removes in Fedora44.

Candidate ff7593c is green on native Linux and Windows in GitHub Actions run
40395688843. Linux: 307 workspace tests / 203 headless tests, strict Clippy,
AppImage startup/relaunch and RPM creation. Windows: 303 workspace tests (7
opt-in ignored), 208 headless tests, both isolated native desktop checks, release
build, NSIS packaging, installed GUI launch using test-only Mesa, and uninstall
all pass. Final Windows executable imports only OS DLLs; static CRT removes the
separate VC++ runtime requirement. All independent Codex reviews are clean.
The final AppImage, RPM and installer plus SHA256SUMS are staged in ignored
`dist/v0.1.0`. Candidate code is pushed on codex/release-0.1. The user has the
installer download and a pending request to check live-game auto-connect,
current area and character data. Do not claim that manual check passed. Final
main integration, tag and public v0.1.0 release await that result; no release or
release tag has been created. This status-only commit reuses ff7593c code checks.

User explicitly authorizes publishing v0.1.0 now and will test the Windows client
manually afterward. This supersedes the earlier pre-publication manual-test stop.
Reuse successful native CI run 40395688843 at ff7593c and its exact three package
artifacts; SHA256SUMS verifies all three locally. Release integration changes only
planning/release documentation, with application/build code unchanged from that
validated commit. Publish on main with the v0.1.0 tag and four download assets.
Windows live-game testing remains pending and must not be described as passed.

## Wiki token persistence (2026-10-27)

v0.1.0 was published on main at ccad30e with all four checksum-verified assets.
The user now requests saving the entered wiki token across restarts. Implement
auto-save/restore and persistent clear, DPAPI on Windows and private Linux file
storage, separate from shareable preferences. No actual user tokens are read
or used in validation. This supersedes the earlier memory-only token design.

Implemented automatic token save/restore, replacement and persistent clear, with
visible storage errors and retry. Windows uses current-user DPAPI; Linux uses a
user-owned 0600 file within a 0700 directory. Credentials remain separate from
shareable settings. Synthetic tests cover restart, replacement, invalid edits,
clear, unsafe paths/permissions and storage failure without credential leakage.

Validation: `cargo fmt --all -- --check`, `git diff --check`, strict workspace
all-target Clippy for Linux and x86_64-pc-windows-gnu passed. Workspace tests:
314 passed / 6 opt-in ignored; headless library: 203 passed. Windows library
build passed and 35 Wiki tests passed under isolated Wine, including DPAPI and
restart/clear behavior. No native Windows live-game test is claimed. Published
v0.1.0 assets remain unchanged; this source change requires a later package build.

Independent `codex review --uncommitted` completed with no actionable findings,
including the new credential store. The supplemental CodeRabbit review also
reported zero findings. Local implementation is complete; no release republished.

## Automatic missing wiki items (2026-10-27)

The user requests automatic uploads of observed Census IDs absent from the wiki.
Implement supported item definitions/icons, with all-tab scheduling, batches of
at most 50 loaded IDs, a 90-second minimum interval and visible pause/status.
The adjacent wiki requires an arbitrary-ID lookup and atomic missing-only writes;
known identities (including name-only mappings) are skipped. Existing token
scope does not support other Census record types. No real credentials or game
snapshots are used for validation; no deployment or release publication requested.

Implemented automatic all-tab catalog capture/check/send with matching character,
build/session freshness, token invalidation, a pause control, no overlapping jobs,
and at least 90 seconds between batches/retries. The shared reader remains
read-only. Missing-only transport rejects old servers and unexpected IDs. The
wiki lookup skips all existing identities; publication atomically skips races.

Validation: 323 workspace tests passed (6 opt-in ignored), 206 headless tests
passed, strict all-target Clippy on Linux and Windows passed, Windows library
build passed and 44 Wiki tests passed under isolated Wine. Formatting and diff
checks pass. Wiki unit tests: 224 passed; local Cloudflare/D1 tests: 26 passed,
including concurrent duplicate contributions and preservation of known entries.
No real token, game snapshot, production upload or Windows live-game test used.

Independent Codex reviews of both repositories completed without actionable
findings, including the untracked automatic scheduler. Wiki check/build/budget
gates passed (zero errors/warnings; 16,195 static files). Server implementation
is committed locally in dcuo-wiki as 3b4d0a6. Both repositories remain local-only
for this change; updated server deployment and companion packaging are required
for installed users. Existing v0.1.0 release assets are unchanged.

## Publish wiki and companion 0.1.1 (2026-10-27, complete)

User explicitly authorizes updating both the wiki and companion installers.
Deploy wiki 3b4d0a6, publish source on main, build/test native Linux and Windows
packages, and publish a new v0.1.1 release with AppImage, RPM, EXE and SHA256SUMS.
Preserve the original v0.1.0 release. Reuse passing source tests and independent
reviews for unchanged implementation; validate version/packaging changes and
new CI artifacts. Windows live-game acceptance remains the user's manual test.

Published https://github.com/ChrisTitusTech/dcuo-overlay/releases/tag/v0.1.1
from tested commit 8900a17. Native package run 40607525764 and cross-platform
checks 40607525989 passed. Linux: 323 workspace / 206 headless tests, AppImage
startup/relaunch and RPM packaging. Windows: 317 workspace / 211 headless tests,
2 native desktop checks, installer GUI startup using test-only Mesa, and uninstall.
Uploaded AppImage, RPM, Windows EXE and SHA256SUMS; all four remote asset digests
and sizes match local files. Packaging review found no actionable defects.

Wiki main 3b4d0a6 is pushed and deployed by the existing Cloudflare Git integration.
Verified active version 45f10b41 at 100% traffic, Ready, for that exact commit.
Wiki GitHub run 40606823931 passed all gates; live homepage returns 200 and
unauthenticated overlay lookup correctly returns 401. The initial direct local
Wrangler attempt lacked credentials; the existing Git deployment completed without
new credentials. No production item submissions or user tokens were used.
Windows live-game acceptance remains pending with the user. Original v0.1.0
assets are preserved. This final status commit changes documentation only.

## Browser links correction (2026-10-27, complete)

User reports Open wiki token settings does nothing in the installed companion.
Confirmed eframe defaults are disabled and the explicitly selected features omit
links; the pinned egui-winit backend logs a warning and does not open URLs without
this feature. Enable the cross-platform eframe links feature, validate Linux and
Windows builds, and update/restart the local installation. Existing tokens and
settings are preserved. Published 0.1.1 artifacts remain unchanged by this fix.

Enabled eframe/links and locked webbrowser 1.2.5. Linux workspace check, strict
Clippy, 323 workspace tests (6 opt-in ignored), Windows all-target cross-check,
format/diff checks and release build pass. A synthetic browser backend probe
received the exact wiki settings URL and fragment. Independent Codex review
reported no actionable findings. Upgraded the owned local installation, verified
its bytes match the new release build, passed two managed X11 startup/relaunch
checks and restarted the previously running companion. No token data was read.
Published 0.1.1 packages are unchanged; this correction is currently local only.

## Publish browser-link correction as 0.1.2 (2026-10-27, complete)

User authorizes updating the releases with the browser-link fix. Publish a new
v0.1.2 with Windows installer, AppImage, RPM and checksums, retaining older releases.
Reuse the completed review/tests of a94701f; validate packaging/version changes
and run native Linux/Windows package gates. No wiki deployment is needed.

Published https://github.com/ChrisTitusTech/dcuo-overlay/releases/tag/v0.1.2
from tested commit 9937da5, including browser-link fix a94701f. Independent Codex
packaging review found no actionable defects. Native package run 40613201776 and
cross-platform checks 40613202175 passed. Linux: 323 workspace / 206 headless tests,
AppImage startup/relaunch and RPM inspection. Windows: 317 workspace / 211 headless
tests, 2 native desktop checks, installer startup and uninstall. Published Windows
EXE, AppImage, RPM and SHA256SUMS; all four remote asset digests and sizes match
local CI artifacts. Earlier releases remain available. No wiki deployment or
user credentials were needed. Windows live-game acceptance remains pending with
the user. This final status update changes documentation only.

## November 24 client executable update

Steam replaced DCGAME.EXE with build `7551aac3` while the launcher was active.
Updated the exact-build fingerprint and read-only offsets for the core reader,
feat archive, Broker response, and item catalog and equipment reads.
Independent review found no missed production offsets or changes to the
reader's ownership and consistency checks.

Live Linux validation covered attachment, current-area map import, valid
position and resources, 4,792 feat definitions, bounded ground-spawn progress,
and local item and equipment capture. Movement and a matching Broker response
were unavailable during sampling. Windows live attachment is pending.

Linux workspace tests passed (323 passed, 6 opt-in ignored), along with 206
headless tests, strict Clippy on Rust 1.95.0, workspace and release builds,
12 installer tests, and the isolated X11 startup and relaunch checks. Windows
GNU all-target compilation passed. Upgraded the owned Linux installation and
verified it byte-for-byte against the release build. The installed binary also
passed an isolated X11 smoke launch with the live game PID.

## December 10 client executable update

Steam replaced DCGAME.EXE with build `51381214` (file mtime Dec 1, 2026).
Updated the exact-build fingerprint and read-only RVAs for the core reader,
feat archive, Broker response, and item catalog; client-manager subobject
offsets (`0x1e74`, `0x21f0`, `0x6ea0`) remained unchanged.

Live Linux validation covered attachment, streaming area (`MMET101`), finite
position and regenerating resources, 4,796 feat definitions, bounded
ground-spawn progress, item catalog capture, and local equipment capture
(35 equipped items, 26 with stat labels). Movement and a matching Broker
response were unavailable during sampling. Windows live attachment is pending.

Linux workspace tests passed (323 passed, 6 opt-in ignored), along with 206
headless tests, `cargo fmt --check`, strict Clippy, release build, 12 installer
tests, and Windows GNU all-target compilation. Upgraded the owned Linux
installation and verified it byte-for-byte against the release build.
