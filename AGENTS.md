# Repository conventions

- Read SPEC.md, ROADMAP.md, and TASKS.md before changing implementation scope.
- Inspect current changes and preserve unrelated work.
- Keep the companion application in Rust; API service changes belong in dcuobot-api.
- Target a normal DWM-managed X11 window on Linux and a normal managed Windows
  desktop window, preferably on a separate monitor from the game.
- Keep memory access read-only and isolate unsafe operations behind bounded,
  testable interfaces. The user explicitly authorized an in-process Broker search
  extension on 2026-10-16; implementation requires proven build, call arguments,
  object lifetime and execution-thread contracts. All existing readers remain
  read-only. The December 10 follow-up authorizes a separate guarded desktop
  executor for configurable combat inputs and local testing. Enable only actions
  with exact-build field, binding, lifetime and execution evidence; never imply
  general combat acceptance from a narrow ability test. Purchases, sales,
  cancellations and unrelated automation remain out of scope.
  The subsequent December 10 approval authorizes implementing an in-process
  combat bridge for the original slot 2/3 ability events and local validation.
  Prove loading, execution-thread, argument, lifetime and teardown contracts in
  isolation before a live call. Existing observation readers stay read-only;
  combat execution uses the game's original events, without desktop key broadcasts.
  The later session explicitly authorizes automatic selection of a hostile NPC
  in range and bounded experimental native slot 2/3 casts despite the unresolved
  release-lifetime requirement. This exception is session-only: one attempt at a
  time, stop on unconfirmed release or no cooldown change, and keep ordinary
  production activation disabled until its acceptance gates pass.
  The subsequent follow-up removes the eight-attempt session cap: an explicit
  session combat toggle may run without a cast-count or duration limit until
  disabled or a safety guard stops it. Keep one pending action and all release,
  cooldown, freshness, context and cancellation checks; do not auto-retry faults.
  The next follow-up keeps requested-on intent through recoverable guards. Treat
  known pre-dispatch interruptions as cooldowns, then automatically rearm only
  with a newer fresh capture and full exact-build/context checks. Explicit Off,
  Stop and emergency Stop cancel recovery. Unknown native delivery, release or
  interrupted confirmation remains latched until an explicit user reset.
  The next explicit request authorizes background native combat while the game
  lacks desktop focus. Scope this to the enabled experimental native bridge;
  retain process/window/thread identity and every gameplay/release/cooldown guard.
  Broker and desktop key input remain foreground-only; never broadcast combat
  keys or steal focus to implement background execution.
  The December 11 follow-up authorizes implementing and locally validating
  activity maintenance for the enabled native combat session. Trace and prove
  the game's original activity path before invoking it; do not patch idle timers
  or AFK flags. Keep activity permission session-only and subject to the same
  process, thread, gameplay, cancellation and uncertain-result guards.
  The subsequent target-timeout fix authorizes automatic recovery after an
  acknowledged completed target-selection event, using newer coherent target
  and gameplay observations plus a cooldown. Empty, selected and unknown target
  states must remain distinct. Transport uncertainty and unconfirmed ability
  delivery/release/cooldown still latch a hold; Off/Stop cancel recovery.
  The next explicit follow-up authorizes automatic recovery from stalled or
  uncertain execution once the previous native host is proven retired, a new
  top-level game-thread observation proves released inputs and an empty input
  queue, and fresh enabled-slot cooldown/resource/gameplay checks pass. Never
  blindly clear faults or replay old intents. Wait while any recovery proof is
  unknown; Off/Stop cancel automatic rearming.
- Reject unsupported game builds and ambiguous profiles rather than guessing.
- Track validity and API comparison per field. Never label all memory verified
  because character identity matched.
- Bind map location to the current session and proven zone/layout/floor context;
  show a live marker only with valid coordinates and a matching calibrated map.
- Do not commit secrets, personal game snapshots, full memory dumps, or proprietary
  game binaries. Prefer synthetic fixtures or minimal sanitized observations.
- Keep documentation and task status aligned with demonstrated capabilities.
- Use simple ASCII punctuation and small, coherent commits after relevant checks.
- Never use Ctrl+Alt combinations for application hotkeys. Ctrl+Shift is allowed.
  Ctrl+Alt function-key shortcuts conflict with Linux virtual-console switching.
- Respect plan-only milestones and explicit user stop points. Publication and
  release actions require explicit authorization.

## Development workers

- The user requests extra workers where useful. Delegate bounded, independent
  research, implementation, tests, or review within the currently authorized
  phase using the assignments in ROADMAP.md. Keep trivial or dependent work serial.
- Explicitly select `gpt-6.1-sol` for each spawned worker. Do not silently replace
  that model if unavailable; report the limitation and continue suitable lead work.
  This does not change the lead agent's model.
- Use at most three extra workers alongside the lead, subject to any lower runtime
  limit. The lead owns spawning and scheduling; workers do not spawn more workers.
- Agree shared interfaces first and assign non-overlapping file ownership, a
  bounded deliverable, required evidence, and a stop point before each assignment.
  Workers request shared-contract changes through the lead.
- The lead owns shared scaffolding/manifests, integration, plan/status updates,
  Git staging/commits, and final checks. Schedule one operator for live game and
  desktop experiments; other workers can analyze sanitized evidence offline.
- Worker completion is input to review, not phase acceptance. Preserve all live
  evidence gates and the user's stop points. These are development agents, not
  permission to create duplicate application readers or game sessions.
