# DCUO Companion 0.3.0

## Highlights

- **Patrol mode & saved routes**:
  - Added two-point **Patrol** controls (**Set A**, **Set B**, **Clear**, and
    toggle) below **Camp** in both the dock and standalone Combat panel.
  - Supports unlimited route lengths using intermediate per-step target
    projection within `native_move`'s `2500u` horizontal / `400u` vertical
    per-step guard.
  - Automatically holds Patrol movement while a living, targetable, hostile
    monster is within combat range and resumes once it clears.
  - Added persistent named saved patrol routes (`saved_patrols` in
    `settings.json`, up to 32 routes) with **Save**, **Load**, and **Del**.
    Loading never auto-arms Patrol.
- **Camp & anti-away improvements**:
  - Added independent **Camp** session toggle with restricted movement
    helper, signed heading correction from measured displacement, outward-move
    pause, and stall retries.
  - Starts guarded camera-axis anti-away independently with Auto Combat off
    and keeps it active across mode changes.
  - Added a rolling native command budget, disconnect-code capture, and
    per-process OS audio **Mute** toggle for DCUO.
  - Removed the temporary 60-second Auto Combat skill interval and added a
    25-second target blacklist after cooldown timeout.
- **Compatibility & reliability**:
  - Masked `KeyBind` modifier checks to the six reflected bits (`0x3f`) across
    `native.rs`, `combat_dispatch.rs`, `native_activity.rs`, and
    `native_move.rs`, fixing false rejections caused by uninitialized upper bits
    in `DCPlayerInput.Bindings`.
  - Kept the native bridge alive on preflight guards and capped Max range at
    `1500`.
- **On Duty feats**:
  - Ranked solo missions by confirmed incomplete feat points, bundled sourced
    Duo/Group/Raid mission feats, and added category filtering.
- **Performance**:
  - Reused cached sorted process mappings with binary search
    (`partition_point`) for reads and scatter batches.
  - Pre-allocated `256 KiB` when reading `/proc/<pid>/maps` and switched the
    100 Hz input validation loop to lightweight `/proc/<pid>/stat` checks
    with 1-second map/metadata refreshes.
  - Reused the X11 validation connection, skipped NPC roster scans when only
    player/dock observations are needed, and sampled high-rate Camp/Patrol
    progress lines on disk to once per second.
