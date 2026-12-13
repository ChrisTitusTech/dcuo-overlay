# Local combat test

Open the normal DCUO Companion and select **Combat**. The supported native
experiment is available there; no command-line flag or start hotkey is required.
Auto Combat starts off. Anti-away starts independently. The release-lifetime
guarantee is still unresolved, so casts require explicit session authorization. The user
removed the previous eight-attempt cap: it runs while toggled on, with no
cast-count or session-duration limit. See
[native activation evidence and limits](combat-native-activation.md).

**Nearby NPCs** follows **Max range** automatically. If enabled slots have
different ranges, the largest applies to the roster. Individual actions keep
their own limits. With no slot 2/3 rules, the radius is editable separately.
The reader checks positions before sorting and querying relationships. A
selected actor outside the radius stays selected but has no roster row.

The experimental Combat tab reads the selected game's loaded NPCs, positions,
health and independently available native hostility/targetability. Relationship
checks cover up to sixteen living NPCs per capture. The living selected NPC and
nearest in-range NPC receive priority; remaining slots rotate through other
living in-range NPCs, then other candidates inside the roster radius. Corpses and non-NPC actors do not
spend this budget. Status reports this capture's checked/living counts. Other
rows retain unknown relationships, and every query result is read afresh;
rotation never reuses an old hostility proof. Partial scans do not establish
that an area is empty.

Local validation of this scan repair checked 14-15 living NPCs per capture at
94 ms median / 101 ms maximum in the sampled crowd, below the unchanged 200 ms
limit. The installed loop confirmed 75 casts and 23 target acquisitions without
a hard hold. Eight acquisitions used candidates beyond the old four-slot
prefix. These are bounded exact-build observations, not general combat or
long-session acceptance.

The first executable profile is the user-requested tray:

| Key | Required native ability name |
| --- | --- |
| 2 | Birds' Blitz |
| 3 | Gravity Well |

Both names must match the loaded definitions and actual keyboard bindings. Each
ability has its own native cooldown and resource check. Special/shared cooldown
modes, changed bindings, missing definitions or unknown state disable the
affected action. The existing exact-build gate remains mandatory.

## Run the local test

1. Open **Combat** in the installed companion. Check the loaded ability names,
   cooldowns and resource states against the game.
2. Choose Birds' Blitz (2), Gravity Well (3), or both. With no saved rules,
   turning on automatic combat loads the tested preset. **Load slot 2/3 preset**
   explicitly replaces existing rules when needed. Advanced rules and diagnostics
   remain available in a collapsed section.
3. Choose whether to **Automatically select a hostile NPC in range**. Existing
   game targets are preserved. A selected hostile target is required before each
   ability; the companion confirms any automatic selection with a fresh read.
4. Turn on **Automatic combat (this session)** with in-game chat and menus
   closed. Game focus is not required for the native background path. The toggle
   stays on through temporary interruptions;
   each arm attempt has its own bounded deadline. Missing observations never
   authorize input or extend an existing request.
5. Turning Auto Combat off leaves Camp and anti-away independent. Use
   **Stop game inputs** or **Ctrl+Shift+F9** to stop all three. **Resume anti-away** on the
   Combat tab resets any input fault and requests activity only after a fresh
   gameplay check.
   Pausing, disconnecting, opening in-game menus/chat or editing
   configuration pauses execution while preserving the on setting. It resumes
   automatically after a cooldown and fresh gameplay checks. Explicit Off/Stop
   cancels those future retries.

There is no cast-count or duration limit after arming. Per-cast readiness,
release/cooldown confirmation and expiring dispatch deadlines still apply.
Recoverable guards enter a cooldown of at least one second. Recovery requires a
new capture newer than the pause boundary and previous same-session sequence,
plus the normal exact-build/context/target/readiness guards. The app never moves
focus back to the game. The explicitly enabled native bridge can cast and select
hostiles while another app is focused; it invokes events only inside the bound
game process. Broker and desktop key-input workflows still require foreground
focus. Game-side chat/menu state, fresh observations and normal readiness/range
checks still gate every native action. Changing settings invalidates execution
before recovery;
resetting preferences turns combat off.

Acknowledged target selections recover automatically if the chosen NPC vanishes
or selection is not confirmed. A newer coherent capture must prove the selected
target, a changed target, or an empty slot after the original two-second deadline.
A changed target is preserved; an empty slot enters the normal cooldown before
another fresh selection. Unknown target reads wait without another action. This
target-only recovery does not clear uncertain native delivery, ability release
or cooldown holds. Those use the separate native reconciliation below.

Outside the Combat tab, with Auto Combat off, the dock reads player and
ability status without scanning nearby NPCs. The reduced observation reports
unavailable roster coverage and cannot authorize a cast or target selection.

**Camp** starts off. Use the switch below Auto Combat to record your current
position. The distance next to the switch is horizontal, in game units. Camp
works with no ability rules or target. It follows the same gameplay guards
as combat and yields to physical movement keys. Return starts beyond 100 units
and stops within 35. Camp pauses when the distance grows by more than five
units between captures. After 250 ms without another such increase, a fresh
position can allow another step. A decrease of more than half a unit after
a submitted step allows multiple steps on one capture. Each step still
checks the live position. Two consistent displacements following acknowledged
steps can correct the angle for this return. After a correction from small
steps Camp can try up to four frames on one capture to establish the new
direction. Longer samples qualify only during sustained inward movement.
Stale samples and large outward knockbacks cannot calibrate the angle.
The anchor and arrival, distance and elevation limits stay unchanged.

After five seconds without progress, Camp waits 250 ms and tries once more.
A second stall pauses the return until you move closer or reset Camp.
Camp steers directly and cannot route around obstacles. Camp-only reconnects
use a separate 250 ms delay. Repeated native proof attempts stay at least
a second apart.

The on-disk combat trace samples successful movement acknowledgements at
most once per second with a running count. The last partial second may only
appear in the recent in-memory trace. An acknowledgement does not prove
that the character moved. Guards and disconnects are outside this sampling.

Switching Auto Combat on or off keeps the anchor. To move it, switch Camp off
and back on at the new location. Stop, a changed game binding or a displacement
over 2500 horizontal or 400 vertical units clears it. Camp with combat off uses
a restricted helper with movement and activity permission only. Turning Camp
off leaves anti-away running without movement permission when combat is off.

Anti-away defaults on at ordinary startup and remains requested when Auto Combat
is turned off. It uses a small original MouseX camera-axis event approximately
every 30 seconds, including in the background. The view may shift slightly.
The activity-only helper has no cast, target selection or movement permissions.
It shares one executor with combat and releases the input reservation between
events so Broker can run. Chat, menus, death, pauses, disconnection and missing
gameplay evidence inhibit input. Smoke mode never enables anti-away.
The native activity result must confirm both consumption and an idle-counter
reset. Unsupported bindings/routes inhibit the event; unknown delivery waits
for native reconciliation. No previous session authorization is reused.

A native preflight rejection that explicitly confirms no original event was
invoked enters the normal cooldown and re-plans from fresh state (ABI3).
An unconfirmed native invocation, release or interrupted/expired confirmation
enters recovery with the toggle still on. The old native host must exit; a new
top-level game-thread observation must prove both ability inputs released, the
input queue empty, chat/menus closed, normal gameplay and every enabled slot
off cooldown with resources. Recovery sends no game input and never replays an
old request. Attempts are separated by at least one second, and a newer coherent
capture is required after successful proof before casting resumes. Unknown or
unsafe state keeps waiting. A dispatch deadline remains fixed; the client drains
its acknowledgement separately so a late valid result is not discarded.
Ctrl+Shift+F9 and
Stop game inputs clear Camp, disable combat and anti-away, and cancel recovery. Restarting
the ordinary launcher requests anti-away only.

The installed recovery build passed a six-minute watch with two owned-executor
interruptions. Both recovered automatically; the watch added 109 confirmed casts
across both slots, with no hard hold. One recovery waited for cooldown readiness
before resuming. This is bounded local validation, not indefinite acceptance.

The existing command remains an optional shortcut to open Combat with observations
and the preset prepared, with Auto Combat off:

```sh
dcuo-companion --combat
```

For loop diagnostics, `DCUO_COMBAT_TRACE=1 dcuo-companion --combat` logs state
transitions. The developer-only `--experimental-combat --pid PID` convenience
retains its explicit initial 30-second start request. Ctrl+Shift+F8 remains an
optional arming shortcut while session permission is enabled. Ctrl+Alt application
shortcuts are never registered.

Casts, target selection and activity share a local budget. Attempts must be
at least 250 ms apart, with at most eight in any rolling five seconds.
Camp steps use a separate timer starting at each reply. The next step waits
at least 16 ms after success or 250 ms after a guard. Only one request can
be in flight at a time.
A physical input conflict pauses new attempts for two seconds. These limits
do not delay Stop, release or confirmation, and waiting does not queue commands.
They are local defaults. The server's kick threshold, if any, remains unknown.

The rotating `combat.log` records UTC event times. A `[cast]` or `[target]`
entry indicates an attempt. A `[guard]` records a skipped action. An `[ack]`
records a successful native reply. Check the subsequent cooldown or target
confirmation to establish the observed game result. Look for `[bridge]` when
a deadline or cancellation sends Stop while a reply is pending. Stop permanently
revokes that helper. A late reply still counts for the original request, and a
dispatched ability still requires its cooldown confirmation before another action.

While attached to a supported build and unpaused, the session reader checks
`UNREAL3/DCGAME/LastDisconnectReason.txt` at its normal sample interval. It ignores
the initial record and logs subsequent complete records as `[disconnect]` with
the file modification time and raw code. Check the preceding minute in
`combat.log` and, across rotation, `combat.log.prev`. Shutdown can write another
code. Writes between samples can be missed, and a code alone does not identify
which event caused a disconnect.

Target and cooldown gaps inhibit actions while observation continues. Missing or
stale baseline readings inhibit every new action for at most two seconds from the
last complete baseline; incomplete readings never renew that deadline. Known
unsafe gameplay, death or ownership changes stop immediately. After an original
Down/Up pair, a fresh held-bit read must confirm release and a newer positive
exact-slot cooldown must arrive within two seconds before any further action.

The prepared rules request a cast once on each observed ready cycle. A confirmed
cooldown/resource-unavailable interval rearms the next cycle; unknown data does
not. Repeated UI frames never repeat the same intent. An ignored request with no
observed readiness transition enters the reconciliation above before a new
ready-cycle attempt. The native declared
range is 2500 game units; the prepared rules use a smaller 2400-unit limit with
an additional uncertainty margin.

Per-dispatch checks reread the current process/pawn/target, native relationships,
cooldown, resources, actual key bindings, chat/menu context and 3D range. Pressing
an action key yourself or holding keyboard modifiers prevents conflicting input;
unrelated movement keys remain yours. Ordinary Num Lock is allowed for the
supported top-row ability keys; unknown/shared modifier mappings, Caps Lock and
other conflicting modifiers remain blocked. Combat and the Broker shortcut cannot own input
simultaneously. Emergency Stop also cancels pending Broker input.

## Evidence and limits

The user identified the live Paradox Reaper and the two ability names. Loaded
definitions and actual bindings independently matched both slots. Paired chat
open/close observations proved the separate native chat flag; UI mode alone stays
GAME while chat is open. Both activation timestamps changed after the user's
manual test, and Gravity Well's cooldown was observed returning to ready.
Birds' Blitz's short cooldown finished before the sampling window; its complete
countdown was not observed in that run.

The bounded native follow-up confirmed both ability releases and cooldowns. Its
earlier bounded live loop completed eight pairs (seven Birds' Blitz, one Gravity
Well) and
five automatic hostile-target acquisitions, then stopped at its former budget
limit. The game remained running. That evidence does not establish long-session
acceptance for the later continuous toggle. Existing read-only readers were
unchanged; execution used original game events without desktop ability broadcasts.

A later local check reproduced an out-of-range preflight being held despite no
original event having run. The repaired ABI3 loop observed 14 confirmed pairs
(11 Birds' Blitz, three Gravity Well), ten automatic target acquisitions, and a
native preflight guard followed by successful recovery/casting without a hard
hold. The current loop remained enabled and waited normally when focus left the
game. Earlier slot 3 mismatch observations had cleared by the live test; both
slots then passed their original name/binding checks.

The ABI4 background test confirmed six Birds' Blitz releases/cooldowns and five
automatic selections during a 35-second foreground-recorded interval. The selected
game window was never foreground in 231 samples; companion, Steam and T3 windows
were. Other gameplay guards remained active. Physical Windows and minimized /
stalled-game acceptance remain separate.

Passive line of sight, server damage and the complete object lifetime/release
contract remain unproven. The exact-build production lifetime gate remains
closed. Automatic attack, held block, dodge chords, arbitrary loadouts, reactive
combat cues, movement and transactions remain unsupported. Native Windows
live-game acceptance remains pending; GNU cross-compilation is not that evidence.

Read-only diagnostics, with an explicitly selected supported PID:

```sh
cargo run --locked --release --no-default-features --bin dcuo-probe -- combat --pid PID
cargo run --locked --release --no-default-features --bin dcuo-probe -- combat-check --pid PID
```

`combat-check` waits for an eligible current hostile target and validates the
dispatch guard without sending any input. It reports failure if none becomes
available within its bounded sampling window.

Rules and observation preferences are stored under the `combat` settings key;
arming and per-session input permission are never saved. Existing settings/maps
and the separate wiki token remain in their own stores. Before reverting to an
older binary that rejects the new settings key, restore the private pre-combat
settings backup as well as the binary using the
[local installation rollback](local-install.md).
