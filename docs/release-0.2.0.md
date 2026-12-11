# DCUO Companion 0.2.0

## Highlights

- **Compact HUD Split Deck UI**: Redesigned dark/light theme (`src/theme.rs`)
  with a persistent collapsible Session & Combat dock, streamlined top tab bar,
  and deduplicated Combat controls when the dock is visible.
- **Combat targeting safety & roster filtering**:
  - Added configurable `Max |dZ|` vertical elevation limit (default `350`) to
    prevent targeting NPCs on different floors/elevations.
  - Capped `Max range` at `2000` with a single compact numeric control.
  - Added a persistent **Monsters only** filter for the nearby NPC roster.
- **Combat trace logging**: Added bounded in-memory and rotated disk logging
  (`~/.local/share/dcuo-companion/combat.log`) for target selections, casts,
  confirmations, and state transitions, separated into a dedicated **Log**
  window while static memory/scan tools live in **Diag**.
- **Stability & performance**:
  - Eliminated Combat tab layout jitter with fixed-height scroll areas,
    reserved notice rows, and fixed-width tabular telemetry.
  - Cached `Arc<session::View>` to avoid per-frame deep clones and added
    adaptive repaint throttling and `RuntimeUpdateKey` deduplication.
  - Persisted `dock_open`, `only_monsters`, and Character Lookup `world`
    preferences automatically.
