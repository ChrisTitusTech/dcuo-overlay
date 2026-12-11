# Native ability activation investigation

The December 10 follow-up authorizes implementing and locally validating a native
bridge instead of broadcasting desktop keys. The Rust bridge now loads through
a thread-specific Windows message hook. Isolated dispatch tests and live
observation passed. The user subsequently approved bounded, session-only native
casts despite the remaining release-lifetime gap, and automatic hostile-NPC
selection. Live slot 2/3 casts and target acquisition now have fresh observation
confirmations. Ordinary production activation stays disabled.

## Identified normal game path

The December 11 stall-recovery follow-up uses ABI6. Fresh pre-dispatch expiry or
cancellation is a typed no-invocation guard; replay remains rejected. Dispatch
deadlines still expire with their source capture, while the client drains a
typed result for a separate bounded three-second acknowledgement window. A Stop
acknowledgement cannot substitute for the original action result.

For uncertain delivery or interrupted cooldown confirmation, the companion
retires the old executor and retains its Windows PID/creation identity. Recovery
is read-only: the new hook proves that old host exited (or its PID was reused),
a fresh top-level game-thread boundary, both slot held bits clear, original input
queue indices empty, the original last-input byte cleared, gameplay/chat/UI idle
and every enabled slot ready with resources. A final coherent reread and a newer
companion capture precede fresh arming. Unknown proof waits with at least a
one-second cooldown. Off/Stop cancel automatic rearming; no old intent is replayed.

The recovery resolver shares the unchanged 70 ms / 8192-read / 1 MiB budget.
Initial live interruption testing exposed duplicate event-plan traversal
exhausting that budget. One exact ownership/input plan now supplies the route;
both held bits are checked directly and the final union rereads all observed
metadata and readiness fields. Each later cast still resolves its own slot ABI.
The repaired live recovery resumed and confirmed both slot 2 and slot 3 cooldowns.

Offline validation passes 464 workspace tests, 292 headless tests, strict Linux
and Windows GNU Clippy, and 12 installer tests. All 26 isolated Wine/Xvfb cases
pass, including previous-host-alive refusal, blocked-to-ready recovery, no
original events during reconciliation, replay/Stop handling and a valid activity
acknowledgement delayed 600 ms beyond its 400 ms dispatch window. An owned
transport fixture also verifies Stop acknowledgement preceding the late original
result without replay. This remains an experimental exact-build session, with
production event lifetime and physical Windows acceptance still open.

Final local deployment validation watched the installed build for 360.17
seconds. Two deliberate interruptions terminated only the companion-owned native
host; each recovered automatically and resumed both slots without toggling combat
or restarting either application. The second recovery waited through nine
not-ready checks. The watch added 109 confirmed casts (84 slot 2, 25 slot 3),
30 target confirmations and 12 activity events, with zero hard holds. Including
startup before that watch, the installed run reached 123 casts (95/28), 35 target
confirmations and 14 activity events. All relevant run errors were the two
deliberate transport interruptions or typed preflight guards that recovered.
The installed binary matches the validated release build; the app remains on.

Exact client SHA-256:
`5138121473841e2edd43e68e71030e9e04044e814499a0c374b7a7480810642d`.
These observations do not apply to another build.

Prefer dispatching the original `DCPlayerInput.SuperpowerTwoDown/Up` and
`SuperpowerThreeDown/Up` script events on the proven game thread. They retain
the game's camera/input checks and normal pawn input handling. This avoids
desktop keyboard events and does not bypass cooldowns, resources or targeting.

Read-only reflected metadata and offline disassembly agree on:

| Contract | Evidence |
| --- | --- |
| Script events | Both slots' Down/Up functions have flags `0x20202`, zero external parameter bytes, eight local bytes and no return value (`0xffff` return offset). The local `DCPlayer` property is not a parameter. |
| Input values | Slot 2 uses input enum 21; slot 3 uses 22. Down passes event 1. Up passes event 6, then deactivates the input. |
| Loadout mapping | Those input values map to attack selections 6/7, whose loaded ability IDs/names were already independently observed. Input enums and attack selections are different contracts. |
| Reflected dispatcher | Actual PlayerInput vtable slot `+0x1d8` points to image RVA `0x1b5d50`. Disassembly constructs an Unreal VM frame and invokes the UFunction exec pointer at `+0x104`. Native arguments are the object, UFunction and parameter buffer. |
| Lower native route | `ActivateSuperAbility` exec wrapper RVA `0xac1e70` reaches implementation `0xb111c0`; matching release reaches `0xb11330`. Its byte argument is an input enum, not an ability ID or tray lookup key. |
| Pawn route | Activation reaches pawn `ActivateInputEvent`, validates ownership/types and enters the normal combo/input queue. `OnActivateAbility` is a downstream notification, not an activation entry point. |

UFunction exec wrappers consume VM frames. They must not be cast to a convenient
typed function pointer and called with guessed arguments. Calling the original
script entry also preserves more game behavior than bypassing it with a lower
native method.

## Bridge implementation and demonstrated limits

No supported external ability-command IPC endpoint or plugin SDK was identified.
The new `native-bridge` workspace crate provides a Rust DLL, a Windows-side host,
and an owned synthetic fixture. The companion uses the host over bounded JSON
pipes. A nonce-named shared mailbox permits one request at a time; requests retain
an absolute deadline and cancellation epoch. Stop disables casts for that host.
An unknown result blocks new actions until a separate read-only reconciliation
proves the old Windows host retired, a new top-level callback, released slot
inputs, an empty queue, gameplay validity and enabled-slot cooldown/resource
readiness. No old request is replayed. Host identity, process creation,
selected HWND/XID and callback ownership are checked before processing.

The DLL is loaded by `SetWindowsHookExW(WH_GETMESSAGE)` on one selected thread.
Only its registered request message is processed. Every callback chains the hook;
reentrant callbacks are rejected. Shutdown stops requests, unhooks and drains
active callbacks. It does not replace game files, create a remote execution
thread, patch executable code or broadcast combat keys. Existing readers remain
read-only. The fixture is never selected implicitly.

Before accepting game requests, the DLL hashes the exact disk executable and
compares loaded executable sections after normalizing PE DIR64 relocations.
Reads, section sizes and verification time are bounded. Optimized helpers are
required for live use: the debug helper exceeded the 500 ms verification budget
and correctly rejected requests. The optimized helper passed.

Static analysis found a concrete thread/boundary candidate. Initialization stores
`GetCurrentThreadId` at image RVA `0x20998c8`; its caller also runs the outer frame
loop. The frame routine calls the engine tick, synchronizes, then enters message
pump `0x23b350` from `0xa2035a`. However, the same pump also runs from nested waits
and shutdown paths. An unrestricted message hook is therefore insufficient:
the bridge matches both the recorded main-loop thread and the actual top-level
frame boundary, rejecting nested/reentrant callbacks. The selected
window's owning thread now matches the stored identity in a live read-only bridge
observation. Four consecutive optimized-build observations matched main thread,
VM depth zero and stack RVAs `0x23b36f`, `0xa2035f`, `0xa18805`. Shutdown returned
success. This establishes a callback boundary, not general ability acceptance.

On gamescope, the managed outer X11 window is not Wine's inner window. The desktop
focus guard retains the outer window. Native selection separately resolves a
visible inner window on the selected game's DISPLAY whose `_NET_WM_PID` equals
the selected DCGAME process, then pins its Wine HWND/process/thread identity.
Selected Xauthority is passed explicitly, including container-visible path
resolution; the companion does not change global environment or log cookies.
The opted-in companion-client observation test passed through this complete
selection, authentication, startup-proof and shutdown path, with cast permission
off and no intent constructed.

The pure `native_game` resolver validates object-table identities, class/owner
chains, dispatcher and UFunction ABI, semantic script digests, read budgets and
stable rereads. Its fixtures are synthetic. `Check` validates without invoking;
it does not bypass the full target/chat/readiness/range guard. Live preflight now
passes for the selected process and supported slot 2/3 profile. The resolver allows
8192 reads / 1 MiB total, at most 4096 bytes per read, within the original 70 ms
budget. The DLL uses a bounded local reader after its independent process, loaded
code and thread proof; external readers retain their existing identity checks.
Windows mapping comparison accounts for the verified image path annotation while
requiring identical address ranges, permissions and other region metadata.

## Explicit background execution

The user subsequently authorizes native combat without desktop foreground focus.
ABI4 adds an explicit `--allow-background` host permission. Real-game background
permission requires experimental native activation; normal/observation modes do
not gain it. Stop clears all activation/background permissions. Every request
still binds the exact game process creation/build, HWND/thread and original
event contract. Gameplay/chat/menu/target/readiness/range/release/cooldown checks
remain unchanged. Broker and desktop key-input focus checks are untouched.
No desktop ability key events or focus changes implement this feature.

The synthetic suite now includes original-target cast and selection while a
second owned process/window is positively verified as foreground. Without the
permission, the original receives no events; with it, the original fixture alone
receives the requested action. The live Linux test then confirmed six slot 2 releases/cooldowns and five target
selections while 231 foreground samples showed only companion, Steam or T3
windows, never the selected game. This establishes the tested background path,
not physical Windows desktop, minimized/stalled game or general lifetime acceptance.

## Proven preflight rejection versus uncertain invocation

ABI3 adds a structured `Guarded` acknowledgement for a fresh validated Cast or
SelectTarget request that invoked no original event. The callback checks request
replay state before marking it fresh, then validates deadlines and marks invocation before
crossing each original event boundary. A normal preflight error can therefore
cool down and re-plan from fresh observations without being mistaken for a cast.
Replay/invalid requests, callback panic, partial Down/Up and transport uncertainty
remain rejected/unknown; the companion inhibits inputs until separate read-only
executor reconciliation succeeds. Human-readable error
text is never used to decide invocation certainty. Local client failures before
sending a request are likewise known no-invocation results.

The December 11 live failure was an out-of-range native preflight rejection
incorrectly latched as an uncertain cast. After installing ABI3, a later native
pointer preflight guard entered cooldown, rearmed, selected a fresh hostile and
completed another release/cooldown-confirmed cast. The observed run included 14
pairs (11 slot 2, three slot 3), ten confirmed target acquisitions and zero hard
holds. The initially mismatched slot 3 later passed its loadout gate; no name or
range validation was relaxed. These are client activation observations, not
server-damage or general lifetime acceptance.

## Session-only experimental acceptance

The Combat screen's **Automatic combat (this session)** toggle (or the optional
`--experimental-combat` developer flag) is an explicit, nonpersistent exception.
The user removed the earlier eight-attempt cap. It permits only slots 2/3,
with no cast-count/session-duration limit and one pending action at a time. A
fresh exact-build baseline and the bound game window are required to arm;
foreground focus is optional only with the explicit native background permission. Each dispatch
rechecks gameplay/chat/menu state, owner, hostile target, range, cooldown,
resources, binding and deadline. No desktop ability keys are broadcast.
The requested-on setting is separate from execution permission. Known
pre-dispatch guard failures enter a cooldown and automatically request rearming
after at least one second with a newer capture/sequence. Every new attempt still
needs full exact-build/context proof. Expiring initial arm attempts never renew
an old request; a later attempt uses newly validated observations.

After Down, Up is freshly resolved and invoked, including release cleanup after a
stop or expiry. A fresh held-state read must show release. The companion then
requires a newer, positive cooldown for that exact slot within two seconds before
another action. Unknown delivery/release, absent cooldown change or interrupted
confirmation requires read-only executor reconciliation across later config/session
updates. Menu/death/ownership/read gaps before dispatch pause
inputs and retain requested-on intent. Off and emergency Stop cancel recovery;
no new action is allowed after an uncertain result until retirement and fresh
quiescence/readiness proof pass.

When no target is selected, the pure planner chooses a fresh living, targetable,
proven hostile NPC in range of an eligible ability. The bridge validates the
current targeting mode and original inherited `UpdateLockTarget(Actor*)` event,
with one eight-byte object parameter in aligned storage. It invokes that event
once, then requires a fresh matching selected target before casting. Existing
targets are preserved. Permission for selection is distinct from cast permission.

Live local observations on December 11 confirmed:

- Birds' Blitz slot 2: original Down/Up events, held bit 0 -> 1 -> 0, followed by
  a fresh positive cooldown. Repeated cooldown cycles also passed.
- Gravity Well slot 3: the same native release and exact-slot cooldown checks.
- Automatic hostile-target acquisition: the original selection event followed
  by a fresh matching target, then a confirmed native cast.
- Earlier bounded validation loop: eight pairs (seven slot 2, one slot 3), five confirmed target
  acquisitions, all releases and cooldowns confirmed, followed by a budget stop.
  No further input was sent after the stop; the game remained running.

These are client activation observations, not proof of server damage or the
complete lifetime contract. No general attack/block/dodge or native Windows
live-game acceptance follows from them.

Transient optional capture failures previously caused false disarms. Combat
identity now uses its own epoch, independent of map-location capture validity.
The experimental runtime inhibits all inputs during missing/stale baseline
readings for at most two seconds from the last valid capture. Incomplete readings
never renew that deadline; known unsafe values stop immediately. Every new
dispatch still requires fresh observations within the configured 500 ms window
and full synchronous native revalidation. Postcondition deadlines do not extend
during missing readings.

## Unresolved release contract

`PAIR_LIFETIME_PROVEN` remains false. Ordinary startup cannot grant execution
permission or arm, and the DLL rejects casts without the separate experimental
permission. Production combat backends no longer send desktop ability taps. Only
the user's session-only exception enables the bounded path described above;
fixture dispatch alone does not open the production gate.

Down can call other game code before returning. Re-resolving Up afterward may
fail, leaving release incomplete; calling a cached pointer instead lacks a proven
lifetime guarantee. This remains a production blocker despite the explicitly accepted session risk. Reflected input types confirm PRESS=1,
TAP=2, REPEAT=4 and RELEASE=6. TAP still sets held input state and has no proven
self-release. A standalone Up can prime a selection and start a timer instead of
queueing a cast; another Up is conditional on unresolved mode/timer semantics and
conflicts with the current idle guard. These alternatives are not enabled.

The VM-depth counter proves entry context, not an object lifetime pin. Exact-build
analysis found only its dispatcher increment/decrement, and the inspected object
destruction entries check destruction flags before invoking virtual methods
without checking that counter. No release guarantee follows from being on the
main thread or retaining controller pointers.

Before production activation, establish all of:

- A safe execution point on the actual UE3 game thread, including reentrancy and
  loading/garbage-collection behavior. The reflected dispatcher mutates shared VM
  globals and is not a thread-safe remote API.
- Execution-time object/function identity, lifetime and parameter-buffer rules.
- Matching Down/Up timing, one bounded expiring request, cancellation and
  acknowledgement, with no replay after an unknown result.
- Exact-build gating and fresh owner, target, range, cooldown, resources and
  chat/menu checks inside the bridge immediately before activation.
- An owned IPC channel and shutdown that stops requests and drains callbacks
  before unloading. Validate loading, dispatch and teardown against an isolated
  fixture before considering the game.

Rust's Windows GNU target, MinGW and Wine work locally. The complete lifetime /
release guarantee remains open. Long-session continuous-combat acceptance is
not established by the earlier eight-cast test. Windows on a physical Windows
desktop also remains untested. This is experimental slot 2/3 automation,
with ordinary production activation still disabled.

## Acknowledged target-selection recovery

The installed loop previously treated every two-second confirmation timeout as
an uncertain cast. A completed target-selection event could therefore latch the
entire loop after an NPC vanished or its selected state was not observed. The
repair separates a completed target watch from an outstanding ability result.

The read-only capture now distinguishes unknown target state, a known empty
slot and a selected lifetime. It rechecks the targeting mode, object membership,
owner/world and selection after relationship/ability processing; missing actor
records cannot establish an empty slot. Later selection planning requires a
fresh explicitly empty slot, in addition to the native execution-time guard.

Only a validated Completed target reply creates the recoverable watch. A newer
coherent expected target confirms it, including late observation. A changed
target is preserved and triggers cooldown/replanning. A capture begun after the
original two-second deadline may prove the slot empty and trigger the same
cooldown. Missing/stale facts wait without another input; interrupted gameplay
requires fresh rearming. Off/Stop cancel recovery. A lost/partial native reply
and every unconfirmed ability delivery/release/cooldown still latch a hold. No
native ABI change or game restart is required for this companion-only repair.

Local validation installed and restarted the companion on the existing game
process. The bounded watch reached 65 release/cooldown-confirmed casts, 21 target
confirmations and eight activity events without a hard hold. The original
two-second target timeout reproduced naturally, entered cooldown from a newer
known-empty capture, automatically reacquired a target and resumed casting.
Later inspection recorded 24 confirmed casts after that recovery without a user
reset. Synthetic regression tests separately cover stale/unknown state, late
matching targets, changed targets, Stop and unchanged ability/transport holds.

## Native activity maintenance

The enabled experimental combat session also sends one original MouseX axis
event every 30 seconds, including when no hostile target is available. This is
real camera activity and can slightly adjust the view. The binding does not move
the character's position, type text or issue an ability. It requires no held key
or paired release. Stop and Off disable activity with combat, and startup never
restores permission. Recoverable interruptions preserve the next scheduled time
so rearming does not introduce extra impulses.

Read-only exact-build analysis separated the client's AFK elapsed counter,
threshold and transition latch from PlayerController.LastActiveTime, which belongs
to another engine idle path. The supported client's current AFK threshold is
300 seconds. The ordinary native input-axis handler resets its elapsed counter
for a positive delta greater than 0.2; normal ticks handle the server-facing AFK
transition. The bridge calls that original handler with delta 0.25, delta time
1/60, the real local controller ID and gamepad false. It never writes the counter
or latch directly, calls a rejected-device branch, or constructs a network command.

The read-only plan requires the current viewport's PlayerManagerInteraction,
single local player/input interaction, exact native axis dispatch chain and the
unique MouseX command `Count bXAxis | Axis aMouseX` without modifiers. Input-axis
delegates must be absent, keyboard/mouse source must already be active, and fresh
owner/world, health, chat/menu and gameplay checks must pass. Changed bindings or
routes reject the operation. Loaded executable code, callback thread/boundary,
process/window identity and cancellation use the existing bridge guards.

ABI5 carries separate activity permission and targetless Activity/CheckActivity
requests. CheckActivity never calls the original handler. Runtime shares the
single executor, waits for pending cast/target confirmations and caps activity's
deadline at the source capture's expiry and freshness limit. Background permission
is inherited only from the explicit experimental native session. A successful
call requires return 1 plus an immediate observed idle counter at most 0.001
seconds. Partial/unknown outcomes revoke native permission and latch a hold;
known preflight guards cool down and revalidate. These observations establish
activity delivery; ordinary-tick Away state and sustained behavior are separately
checked live. Physical Windows and general combat lifetime acceptance remain open.

Local validation on December 11 installed the matching optimized ABI5 helpers
and companion. A read-only CheckActivity passed before live execution. The
350.07-second watch collected 176 samples with no Away flag and a maximum idle
counter of 31.46 seconds against the current 300-second threshold. The last 322
seconds of foreground samples belonged only to other applications. The watch
spanned the small cadence-preservation app upgrade; the final run recorded eight
confirmed activity events, 54 release/cooldown-confirmed ability pairs and 37
confirmed target selections without a hard hold at evidence capture. Known
preflight interruptions recovered. The restarted game session began with Away
clear, so an already-Away recovery transition was not separately induced.

## Reproduction

Build and run the owned fixture only on a private desktop:

```sh
cargo build -p dcuo-native-bridge --target x86_64-pc-windows-gnu
DCUO_NATIVE_ISOLATED=1 xvfb-run -a python3 scripts/check_native_bridge.py
cargo build --release -p dcuo-native-bridge --target x86_64-pc-windows-gnu
```

Twenty-four fixture cases passed, including target-only permission and selection,
selection cancellation/expiry, paired slot 2/3 events, nested-boundary cancellation,
deferred absolute-deadline expiry, and disabled casting. Replay and expired
requests reject; fresh casts after Stop reject for both slots without changing
event counts. Guarded cast and selection cases prove zero events; partial Down cases for both
slots prove one mandatory cleanup Up and no retry. Fixture and host exit cleanly.
Eight activity cases additionally cover the exact six-argument Windows axis ABI,
separate permission, check-only/no-event behavior, background permission, replay,
preflight guards, cancellation/expiry, Stop and uncertain postconditions.
The script creates and removes a
private Wine prefix and never selects a game process.

For a local development installation, copy only `dcuo-native-host.exe` and the
optimized Windows DLL (now renamed `dcuo_native_bridge_v6.dll`) into a new immutable
subdirectory of `~/.local/libexec/dcuo-companion/native/`. Point `current` there
using a symlink. Do not overwrite a DLL already loaded by Wine. The client
resolves the directory once so the host and DLL come from the same installation.
The fixture is not installed. An explicit `DCUO_NATIVE_BRIDGE_DIR` overrides the
base directory for development. ABI6 helpers reject mismatched protocol versions.

The installed companion uses the tested helper pair through `current`. Normal
launcher startup stays disarmed. Open Combat, choose abilities and auto-targeting,
then turn on **Automatic combat (this session)**. The game can remain in the
background while its normal gameplay state is valid. Temporary guard
interruptions retain the toggle and pause execution; recovery waits for a cooldown and newer observations. Each cast still
requires release/cooldown confirmation. Off, Stop and preference resets revoke
intent; config edits pause for revalidation. Permission is not saved. The
advanced developer command remains available for another explicit experimental session with the current game process:

```sh
~/.local/bin/dcuo-companion --experimental-combat --pid <game-pid>
```

Each arm attempt keeps its original bounded deadline; it does not need a
foreground game when the explicit background permission is active. The
Combat surface shows ability toggles, auto-target control, the session toggle,
Stop and the current stop reason. Ctrl+Shift+F9 is emergency Stop; Ctrl+Shift+F8
can arm while session permission is enabled. No Ctrl+Alt shortcuts are registered.
The application never restores focus. It may rearm after recoverable guards while requested on,
and reconciles uncertain results with the read-only retirement/readiness proof.
Ordinary launcher
startup keeps production activation disabled; permission is not saved.

The local companion installer still owns only its documented executable,
launcher and icon; native helper packaging/rollback is a separate incomplete
release gate. Released packages are unchanged.
