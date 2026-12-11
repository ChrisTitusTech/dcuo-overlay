# Local combat test

The user has requested replacing desktop key broadcasting. Key-based live tests
are stopped; no automatic cast cycle was accepted. The
[native activation investigation](combat-native-activation.md) identifies the
game's original ability event path and the bridge contracts still required.
The desktop controls below document the previous experimental transport.

The experimental Combat tab reads the selected game's loaded NPCs, positions,
health and independently available native hostility/targetability. Relationship
checks currently cover the selected target and nearest candidates, up to four
per capture. Other rows retain unknown relationships. Partial scans do not
establish that an area is empty.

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

```sh
dcuo-companion --combat
```

This opens Combat, enables observations and prepares the requested two rules
when no rules are saved. It starts disarmed. Existing rules are preserved.

1. Check that both ability names, cooldowns and resource states match the game.
   The nearby list marks the current game target; the companion never selects a
   target for you. Distances are game units, not a claimed meter calibration.
2. Enable **Allow automatic inputs for this session** in Combat.
3. Return to the game, target a living hostile NPC and press/release
   **Ctrl+Shift+F8**. The shortcut must be released before input begins.
4. Use **Ctrl+Shift+F9** or **Stop game inputs** to stop. Changing focus, pausing,
   disconnecting, changing configuration or losing required player/input context
   suspends execution and requires another deliberate arm.

These shortcuts replace the original Ctrl+Alt function-key bindings, which
conflicted with Linux virtual-console switching. For loop diagnostics, launch
`DCUO_COMBAT_TRACE=1 dcuo-companion --combat` to log input state transitions.

Arming may wait for a valid target; it does not request a cast by itself. Target
and cooldown gaps inhibit actions while observation continues. A failed capture
can wait only until the previous capture's existing freshness deadline, with no
input during the gap. Missing data never extends that deadline. An arm request
waits at most two seconds for release and fresh binding/context proof.

The prepared rules request a cast once on each observed ready cycle. A confirmed
cooldown/resource-unavailable interval rearms the next cycle; unknown data does
not. Repeated UI frames never repeat the same intent. An ignored request with no
observed readiness transition is not retried continuously. The native declared
range is 2500 game units; the prepared rules use a smaller 2400-unit limit with
an additional uncertainty margin.

Per-press checks reread the current process/pawn/target, native relationships,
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

These are ordinary cast requests against the current target. Passive line of
sight, final game acceptance and damage/hits are not established by the geometric
range check or OS delivery. The UI reports unknown outcomes instead of claiming
a successful cast. Automatic attack, held block, dodge chords, arbitrary loadouts
and reactive combat cues remain unsupported. There is no automatic aiming,
target acquisition, movement or transaction automation.

The polling/capture budgets target cooldown-driven abilities. They do not
establish timing for reactive defensive moves. Linux input pairs have isolated
Xvfb evidence; Windows pairs have isolated Wine evidence and cross-compilation.
Native Windows live-game acceptance remains pending. Blocking OS/display calls
and abrupt process failure are not proven held-input cleanup contracts, so held
inputs remain disabled.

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
