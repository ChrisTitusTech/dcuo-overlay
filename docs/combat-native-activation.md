# Native ability activation investigation

The December 10 follow-up authorizes implementing and locally validating a native
bridge instead of broadcasting desktop keys. The Rust bridge now loads through
a thread-specific Windows message hook. Isolated dispatch tests and live
observation passed. No live ability event was invoked. Automatic casting stays
blocked because the complete event lifetime/release contract remains unproven.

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

## Bridge implementation and demonstrated limits

No supported external ability-command IPC endpoint or plugin SDK was identified.
The new `native-bridge` workspace crate provides a Rust DLL, a Windows-side host,
and an owned synthetic fixture. The companion uses the host over bounded JSON
pipes. A nonce-named shared mailbox permits one request at a time; requests retain
an absolute deadline and cancellation epoch. Stop disables casts for that host.
There is no retry after an unknown result. Host identity, process creation,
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
future validation must match both the recorded main-loop thread and the actual
top-level frame boundary, rejecting nested/reentrant callbacks. The selected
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
it does not bypass the full target/chat/readiness/range guard. Live full dispatch
validation was not completed: the selected target/controlled pawn changed during
the follow-up sample. No substitute target was used to authorize a cast.

## Unresolved release contract

`PAIR_LIFETIME_PROVEN` remains false. The UI cannot grant execution permission,
the runtime refuses arming and the DLL refuses live activation. Production combat
backends no longer send desktop ability taps. The candidate game event call is
behind this closed gate; fixture dispatch alone does not open it.

Down can call other game code before returning. Re-resolving Up afterward may
fail, leaving release incomplete; calling a cached pointer instead lacks a proven
lifetime guarantee. Neither is acceptable. Reflected input types confirm PRESS=1,
TAP=2, REPEAT=4 and RELEASE=6. TAP still sets held input state and has no proven
self-release. A standalone Up can prime a selection and start a timer instead of
queueing a cast; another Up is conditional on unresolved mode/timer semantics and
conflicts with the current idle guard. These alternatives are not enabled.

The VM-depth counter proves entry context, not an object lifetime pin. Exact-build
analysis found only its dispatcher increment/decrement, and the inspected object
destruction entries check destruction flags before invoking virtual methods
without checking that counter. No release guarantee follows from being on the
main thread or retaining controller pointers.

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

Rust's Windows GNU target, MinGW and Wine work locally. Lifetime/release and live
ability/cooldown acceptance remain open. Windows on a physical Windows desktop
also remains untested. This is a guarded prototype, not working automatic combat.

## Reproduction

Build and run the owned fixture only on a private desktop:

```sh
cargo build -p dcuo-native-bridge --target x86_64-pc-windows-gnu
DCUO_NATIVE_ISOLATED=1 xvfb-run -a python3 scripts/check_native_bridge.py
cargo build --release -p dcuo-native-bridge --target x86_64-pc-windows-gnu
```

Four fixture cases passed: paired slot 2/3 events, nested-boundary cancellation,
deferred absolute-deadline expiry, and disabled casting. Replay and expired
requests reject; fresh casts after Stop reject for both slots without changing
event counts. Fixture and host exit cleanly. The script creates and removes a
private Wine prefix and never selects a game process.

For a local development installation, place only `dcuo-native-host.exe` and
`dcuo_native_bridge.dll` from the optimized Windows build in
`~/.local/libexec/dcuo-companion/native/`. The fixture is not installed. An explicit
`DCUO_NATIVE_BRIDGE_DIR` overrides that directory for development. The local
companion installer still owns only its documented executable, launcher and icon;
native helper packaging/rollback is a separate incomplete release gate.
