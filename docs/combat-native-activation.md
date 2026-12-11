# Native ability activation investigation

The December 10 follow-up requests an alternative to broadcasting desktop keys.
Key-based live testing has stopped and the companion was closed. No native
ability call, injected helper or game-memory write was performed. The installed
desktop test is not an accepted automatic-casting implementation.

## Identified normal game path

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

## Required bridge and remaining gates

No supported ability-command IPC endpoint, installed native bridge or plugin SDK
was identified. The debugger/logging/crash pipe strings found in the client do
not establish a production ability endpoint. The previous Broker investigation
never produced a usable injected bridge.

A native executor therefore needs an in-process component. A thread-specific
Windows message-hook DLL is a reversible loading candidate for isolated testing;
it would avoid replacing game files or using a renderer callback. Imports alone
do not prove that Wine loads it correctly or that its callback is a safe place
to invoke game functions. A loader thread must never invoke ability functions.

Static analysis found a concrete thread/boundary candidate. Initialization stores
`GetCurrentThreadId` at image RVA `0x20998c8`; its caller also runs the outer frame
loop. The frame routine calls the engine tick, synchronizes, then enters message
pump `0x23b350` from `0xa2035a`. However, the same pump also runs from nested waits
and shutdown paths. An unrestricted message hook is therefore insufficient:
future validation must match both the recorded main-loop thread and the actual
top-level frame boundary, rejecting nested/reentrant callbacks. The selected
window's owning thread has not yet been tied to that stored identity in a live
read-only bridge observation.

Before any live call, establish all of:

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

Rust's Windows GNU target, MinGW and Wine are now available locally, so the old
toolchain blocker is resolved. Thread/lifetime/bridge acceptance remains open.
There is no native activation implementation ready to install yet.
