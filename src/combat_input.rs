//! Exclusive desktop ownership and a fail-closed combat execution worker.
//!
//! OS delivery is not game acceptance. Only bounded taps are implemented;
//! holds/chords remain blocked pending process-failure release evidence.
use crate::combat::{Action, ActionKind, Binding, Config, Intent, Primitive, Snapshot};
use crate::native_bridge_protocol as wire;
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};
#[path = "camp_return.rs"]
mod camp_return;
use camp_return::{
    CampReturn, ExitFlightDecision, ExitFlightGuard, HoldDecision, PATROL_MAX_HOLD_WITHOUT_ACTION,
    PATROL_STUCK_PAUSE, PatrolHoldGuard, PatrolWatchdog, Step,
};

#[cfg(target_os = "linux")]
#[path = "combat_input_linux.rs"]
mod platform;
#[cfg(target_os = "windows")]
#[path = "combat_input_windows.rs"]
mod platform;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Owner {
    Broker = 1,
    Combat = 2,
}
static OWNER: AtomicU8 = AtomicU8::new(0);
static STOP_GENERATION: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
/// A lease never transfers ownership and releases only its own reservation.
#[derive(Debug)]
pub struct Lease {
    owner: Owner,
    generation: u64,
}
pub fn reserve(requested: Owner) -> Result<Lease, String> {
    let generation = STOP_GENERATION.load(Ordering::Acquire);
    OWNER
        .compare_exchange(0, requested as u8, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| format!("Desktop input already reserved by {:?}", owner()))?;
    Ok(Lease {
        owner: requested,
        generation,
    })
}
pub fn owner() -> Option<Owner> {
    match OWNER.load(Ordering::Acquire) {
        1 => Some(Owner::Broker),
        2 => Some(Owner::Combat),
        _ => None,
    }
}
impl Lease {
    /// Broker and combat must check this before each press and during waits.
    pub fn cancelled(&self) -> bool {
        self.generation != STOP_GENERATION.load(Ordering::Acquire)
    }
}
impl Drop for Lease {
    fn drop(&mut self) {
        let _ = OWNER.compare_exchange(self.owner as u8, 0, Ordering::AcqRel, Ordering::Acquire);
    }
}
/// Preempt by cancellation, never by stealing another worker's live reservation.
/// Broker checks Lease::cancelled and releases its own inputs before dropping it.
pub fn emergency_stop() {
    STOP_GENERATION.fetch_add(1, Ordering::AcqRel);
}
pub(crate) fn cancellation_generation() -> u64 {
    STOP_GENERATION.load(Ordering::Acquire)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Disarmed,
    Blocked,
    CoolingDown,
    Armed,
    Executing,
    Stopped,
}
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: State,
    pub reason: String,
}
impl Default for Status {
    fn default() -> Self {
        Self {
            state: State::Disarmed,
            reason: "Disarmed; Ctrl+Shift+F8 arms, Ctrl+Shift+F9 stops".into(),
        }
    }
}
// Camp resumes on its own cadence. Physical conflicts and repeated native
// recovery proofs retain their longer, independent backoffs.
pub(crate) const CAMP_RETRY: Duration = Duration::from_millis(250);

/// A camp belongs to one selected process, character and world.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct CampAnchor {
    pub(crate) binding: Binding,
    xyz: [f64; 3],
}
impl CampAnchor {
    const MAX_DRIFT: f64 = 100.0;
    const ARRIVAL_RADIUS: f64 = 35.0;

    pub(crate) fn capture(config: &Config, snapshot: &Snapshot, now: Instant) -> Option<Self> {
        // Camp needs capture limits, not a valid set of ability rules.
        let config = Config {
            enabled: true,
            freshness_ms: config.freshness_ms,
            maximum_skew_ms: config.maximum_skew_ms,
            intent_ttl_ms: config.intent_ttl_ms,
            ..Config::default()
        };
        crate::combat::base_valid(&config, snapshot, now).ok()?;
        let binding = &snapshot.binding;
        let pos = observed(&snapshot.player.position, &config, snapshot, now)?;
        if binding.build != crate::native::PROFILE_ID
            || binding.profile != crate::native::COMBAT_ACTION_PROFILE
            || binding.pawn == 0
            || pos.world != binding.world
            || !pos.xyz.iter().all(|v| v.is_finite())
        {
            return None;
        }
        Some(Self {
            binding: binding.clone(),
            xyz: pos.xyz,
        })
    }

    pub(crate) fn from_binding_xyz(binding: Binding, xyz: [f64; 3]) -> Option<Self> {
        if binding.build != crate::native::PROFILE_ID
            || binding.profile != crate::native::COMBAT_ACTION_PROFILE
            || binding.pawn == 0
            || !xyz.iter().all(|v| v.is_finite())
        {
            return None;
        }
        Some(Self { binding, xyz })
    }

    pub(crate) fn xyz(&self) -> [f64; 3] {
        self.xyz
    }

    pub(crate) fn distance_to(&self, current: &Self) -> f64 {
        self.horizontal_distance(current.xyz)
    }

    fn horizontal_distance(&self, xyz: [f64; 3]) -> f64 {
        (xyz[0] - self.xyz[0]).hypot(xyz[1] - self.xyz[1])
    }

    fn decision_with_limits(
        &self,
        pos: &crate::combat::Position,
        returning: bool,
        max_distance: f64,
        max_vertical: f64,
    ) -> CampDecision {
        if pos.world != self.binding.world || !pos.xyz.iter().all(|v| v.is_finite()) {
            return CampDecision::Wait;
        }
        let drift = self.horizontal_distance(pos.xyz);
        if !drift.is_finite() {
            return CampDecision::Wait;
        }
        if drift > max_distance || (pos.xyz[2] - self.xyz[2]).abs() > max_vertical {
            CampDecision::Clear
        } else if returning && drift <= Self::ARRIVAL_RADIUS {
            CampDecision::Arrived(drift)
        } else if returning || drift > Self::MAX_DRIFT {
            CampDecision::Move(drift)
        } else {
            CampDecision::Wait
        }
    }

    fn decision(&self, pos: &crate::combat::Position, returning: bool) -> CampDecision {
        self.decision_with_limits(pos, returning, 2500.0, 400.0)
    }
}

#[derive(Debug, PartialEq)]
enum CampDecision {
    Wait,
    Clear,
    Move(f64),
    Arrived(f64),
}

/// A two-point patrol belongs to one selected process, character and world.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PatrolRoute {
    pub(crate) binding: Binding,
    pub(crate) points: [CampAnchor; 2],
    /// Waypoint index initially targeted (0 = A, 1 = B).
    pub(crate) start_index: usize,
}
impl PatrolRoute {
    const STEP_HORIZON: f64 = 2_000.0;
    const STEP_VERTICAL_LIMIT: f64 = 350.0;
    const MAX_VERTICAL_DRIFT: f64 = 400.0;

    pub(crate) fn new(points: [CampAnchor; 2], current: Option<&CampAnchor>) -> Option<Self> {
        let [a, b] = &points;
        if a.binding != b.binding {
            return None;
        }
        let dist = a.horizontal_distance(b.xyz);
        let dz = (a.xyz[2] - b.xyz[2]).abs();
        if !dist.is_finite() || !dz.is_finite() {
            return None;
        }
        // Start toward whichever waypoint is farther from the player.
        let start_index = match current.filter(|c| c.binding == a.binding) {
            Some(c) if c.distance_to(a) <= c.distance_to(b) => 1,
            _ => 0,
        };
        Some(Self {
            binding: a.binding.clone(),
            points,
            start_index,
        })
    }
    /// Projects a distant patrol waypoint onto an intermediate target within
    /// native_move's per-step 2500u horizontal / 400u vertical bounds.
    pub(crate) fn step_target(pos: [f64; 3], target: [f64; 3]) -> [f32; 3] {
        let dx = target[0] - pos[0];
        let dy = target[1] - pos[1];
        let dz = target[2] - pos[2];
        let dist = dx.hypot(dy);
        let (tx, ty) = if dist > Self::STEP_HORIZON {
            let scale = Self::STEP_HORIZON / dist;
            (pos[0] + dx * scale, pos[1] + dy * scale)
        } else {
            (target[0], target[1])
        };
        let tz = pos[2] + dz.clamp(-Self::STEP_VERTICAL_LIMIT, Self::STEP_VERTICAL_LIMIT);
        [tx as f32, ty as f32, tz as f32]
    }
    pub(crate) fn elevation_offset(&self, z: f64) -> f64 {
        let low = self.points[0].xyz[2].min(self.points[1].xyz[2]);
        let high = self.points[0].xyz[2].max(self.points[1].xyz[2]);
        if !z.is_finite() || !low.is_finite() || !high.is_finite() {
            return f64::INFINITY;
        }
        if z < low {
            low - z
        } else if z > high {
            z - high
        } else {
            0.0
        }
    }
    pub(crate) fn distance(&self) -> f64 {
        self.points[0].distance_to(&self.points[1])
    }
    pub(crate) fn label(index: usize) -> &'static str {
        if index == 0 { "A" } else { "B" }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum InputMode {
    Activity,
    Camp,
    Combat,
}

#[derive(Clone)]
struct Update {
    mode: InputMode,
    config: Config,
    snapshot: Option<Snapshot>,
    intent: Option<Intent>,
}
#[derive(Default)]
struct Mailbox {
    authorization: Option<(Config, Option<Binding>, InputMode)>,
    move_authorization: Option<(Config, Option<Binding>, InputMode)>,
    latest: Option<Update>,
    camp: Option<Arc<CampAnchor>>,
    patrol: Option<Arc<PatrolRoute>>,
    patrol_target: usize,
    stop: bool,
    pause: bool,
    fault: Option<Status>,
    arm_request: Option<(Instant, u64, u64)>,
    shutdown: bool,
    status: Status,
    events: VecDeque<Status>,
}
struct Shared {
    experimental: bool,
    arm_epoch: std::sync::atomic::AtomicU64,
    authorization_epoch: std::sync::atomic::AtomicU64,
    move_authorization_epoch: std::sync::atomic::AtomicU64,
    replan_rules: Mutex<std::collections::BTreeSet<u64>>,
    mailbox: Mutex<Mailbox>,
    wake: Condvar,
    stop: AtomicBool,
}
pub struct Runtime {
    shared: Arc<Shared>,
    worker: Option<JoinHandle<()>>,
}
impl Default for Runtime {
    fn default() -> Self {
        Self::new()
    }
}
impl Runtime {
    pub fn new() -> Self {
        Self::create(false)
    }
    /// Session-only exception, never persisted or enabled by the normal constructor.
    pub fn new_experimental() -> Self {
        Self::create(true)
    }
    fn create(experimental: bool) -> Self {
        let shared = Arc::new(Shared {
            experimental,
            arm_epoch: std::sync::atomic::AtomicU64::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            replan_rules: Mutex::new(std::collections::BTreeSet::new()),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let worker = thread::Builder::new()
            .name("combat-input-watchdog".into())
            .spawn(move || run(worker_shared));
        match worker {
            Ok(worker) => Self {
                shared,
                worker: Some(worker),
            },
            Err(e) => {
                publish(
                    &shared,
                    State::Blocked,
                    format!("Input worker unavailable: {e}"),
                );
                Self {
                    shared,
                    worker: None,
                }
            }
        }
    }
    /// Replaces the pending observation/intent; never queues an action backlog.
    pub fn update(&self, config: Config, snapshot: Option<Snapshot>, intent: Option<Intent>) {
        let _ = self.submit(config, snapshot, intent, None, false);
    }
    pub(crate) fn camp(&self) -> Option<Arc<CampAnchor>> {
        self.shared.mailbox.lock().ok()?.camp.clone()
    }
    pub(crate) fn set_camp(&self, camp: Option<CampAnchor>) {
        if let Ok(mut m) = self.shared.mailbox.lock() {
            if camp.is_some() {
                m.patrol = None;
            }
            m.camp = camp.map(Arc::new);
        }
        self.shared.wake.notify_one();
    }
    pub(crate) fn patrol(&self) -> Option<Arc<PatrolRoute>> {
        self.shared.mailbox.lock().ok()?.patrol.clone()
    }
    pub(crate) fn take_replan_rules(&self) -> Vec<u64> {
        self.shared
            .replan_rules
            .lock()
            .map(|mut rules| {
                let drained = rules.iter().copied().collect();
                rules.clear();
                drained
            })
            .unwrap_or_default()
    }
    pub(crate) fn patrol_target(&self) -> usize {
        self.shared
            .mailbox
            .lock()
            .map(|m| m.patrol_target)
            .unwrap_or(0)
    }
    pub(crate) fn set_patrol(&self, patrol: Option<PatrolRoute>) {
        if let Ok(mut m) = self.shared.mailbox.lock() {
            if let Some(route) = patrol {
                m.camp = None;
                m.patrol_target = route.start_index;
                m.patrol = Some(Arc::new(route));
            } else {
                m.patrol = None;
            }
        }
        self.shared.wake.notify_one();
    }
    /// Publish permission and the deliberate arm request in one mailbox operation.
    /// The caller's original deadline is retained while observations connect.
    pub fn arm_with_update(
        &self,
        config: Config,
        snapshot: Option<Snapshot>,
        deadline: Instant,
    ) -> bool {
        self.arm_at_generation(config, snapshot, deadline, cancellation_generation())
    }
    pub fn arm_at_generation(
        &self,
        config: Config,
        snapshot: Option<Snapshot>,
        deadline: Instant,
        generation: u64,
    ) -> bool {
        self.submit(config, snapshot, None, Some((deadline, generation)), false)
    }
    /// Only an explicit user start/reset may clear an uncertain native result.
    pub fn reset_fault(&self) {
        self.shared.arm_epoch.fetch_add(1, Ordering::AcqRel);
        if let Ok(mut m) = self.shared.mailbox.lock() {
            m.fault = None;
            m.arm_request = None;
            m.status = Status::default();
        }
    }
    pub fn fault(&self) -> Option<Status> {
        self.shared
            .mailbox
            .lock()
            .map(|m| m.fault.clone())
            .unwrap_or_else(|_| {
                Some(Status {
                    state: State::Blocked,
                    reason: "Input mailbox fault".into(),
                })
            })
    }
    /// Cancel execution promptly while retaining the user's requested-on intent.
    pub fn pause(&self) {
        self.shared.arm_epoch.fetch_add(1, Ordering::AcqRel);
        self.shared.stop.store(true, Ordering::Release);
        if let Ok(mut m) = self.shared.mailbox.lock() {
            m.pause = true;
            m.arm_request = None;
            if let Some(u) = m.latest.as_mut() {
                u.intent = None;
            }
        }
        self.shared.wake.notify_one();
    }
    pub(crate) fn activity_update(
        &self,
        mut config: Config,
        snapshot: Option<Snapshot>,
        arm: Option<(Instant, u64)>,
    ) -> bool {
        if !self.shared.experimental {
            return false;
        }
        config.rules.clear();
        config.auto_target = false;
        self.submit(config, snapshot, None, arm, true)
    }
    fn submit(
        &self,
        config: Config,
        snapshot: Option<Snapshot>,
        intent: Option<Intent>,
        arm_deadline: Option<(Instant, u64)>,
        without_combat: bool,
    ) -> bool {
        let intent = snapshot.as_ref().and(intent);
        let mut auth_bump_reason = None;
        let accepted = if let Ok(mut m) = self.shared.mailbox.lock() {
            let mode = if !without_combat {
                InputMode::Combat
            } else if m.camp.is_some() || m.patrol.is_some() {
                InputMode::Camp
            } else {
                InputMode::Activity
            };
            let binding = snapshot.as_ref().map(|s| s.binding.clone());
            if let Some(reason) = authorization_change_reason(
                m.authorization.as_ref(),
                mode,
                &config,
                binding.as_ref(),
            ) {
                self.shared
                    .authorization_epoch
                    .fetch_add(1, Ordering::AcqRel);
                if m.authorization.is_some() {
                    auth_bump_reason = Some(reason);
                }
                m.authorization = Some((config.clone(), binding.clone(), mode));
            }
            // A transient missing snapshot (`Some(B) -> None`) still bumps
            // `authorization_epoch` above so combat/target/activity cancel
            // immediately. For an in-flight single-frame move_step (which
            // re-validates in-process on the game thread), preserve the last
            // non-None binding so one dropped reader frame does not tear down
            // and respawn the native helper; any mode/config change or changed
            // non-None binding still bumps `move_authorization_epoch`.
            let move_binding = binding.clone().or_else(|| {
                m.move_authorization
                    .as_ref()
                    .and_then(|(_, old, _)| old.clone())
            });
            if m.move_authorization
                .as_ref()
                .is_none_or(|(old_config, old_binding, old_mode)| {
                    *old_mode != mode || old_config != &config || old_binding != &move_binding
                })
            {
                self.shared
                    .move_authorization_epoch
                    .fetch_add(1, Ordering::AcqRel);
                m.move_authorization = Some((config.clone(), move_binding, mode));
            }
            m.latest = Some(Update {
                mode,
                config,
                snapshot,
                intent,
            });
            if let Some((deadline, generation)) = arm_deadline {
                if m.fault.is_some() || m.stop || m.pause || generation != cancellation_generation()
                {
                    false
                } else {
                    m.arm_request = Some((
                        deadline.min(Instant::now() + Duration::from_secs(30)),
                        generation,
                        self.shared.arm_epoch.load(Ordering::Acquire),
                    ));
                    m.status = Status {
                        state: State::Disarmed,
                        reason: "Arm requested; waiting for fresh validated gameplay".into(),
                    };
                    true
                }
            } else {
                true
            }
        } else {
            return false;
        };
        if !cfg!(test)
            && let Some(reason) = auth_bump_reason
        {
            crate::combat_log::record("auth", format!("epoch bumped ({reason})"));
        }
        if accepted {
            self.shared.wake.notify_one();
        }
        accepted
    }
    #[cfg(all(test, feature = "window"))]
    pub(crate) fn experimental_without_worker() -> Self {
        Self {
            shared: Arc::new(Shared {
                experimental: true,
                arm_epoch: std::sync::atomic::AtomicU64::new(0),
                authorization_epoch: std::sync::atomic::AtomicU64::new(0),
                move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
                replan_rules: Mutex::new(std::collections::BTreeSet::new()),
                mailbox: Mutex::new(Mailbox::default()),
                wake: Condvar::new(),
                stop: AtomicBool::new(false),
            }),
            worker: None,
        }
    }
    #[cfg(all(test, feature = "window"))]
    pub(crate) fn test_complete_cancellation(&self) {
        let mut m = self.shared.mailbox.lock().unwrap();
        m.stop = false;
        m.pause = false;
    }
    #[cfg(all(test, feature = "window"))]
    pub(crate) fn test_publish(&self, state: State, reason: &str) {
        publish(&self.shared, state, reason);
    }
    #[cfg(all(test, feature = "window"))]
    pub(crate) fn test_has_arm_request(&self) -> bool {
        self.shared.mailbox.lock().unwrap().arm_request.is_some()
    }
    pub fn stop(&self) {
        self.shared.arm_epoch.fetch_add(1, Ordering::AcqRel);
        self.shared.stop.store(true, Ordering::Release);
        if let Ok(mut m) = self.shared.mailbox.lock() {
            m.stop = true;
            m.arm_request = None;
            if let Some(u) = m.latest.as_mut() {
                u.intent = None;
            }
        }
        self.shared.wake.notify_one();
    }
    pub fn status(&self) -> Status {
        self.shared
            .mailbox
            .lock()
            .map(|m| m.status.clone())
            .unwrap_or(Status {
                state: State::Blocked,
                reason: "Input mailbox fault".into(),
            })
    }
    pub fn poll(&self) -> Option<Status> {
        self.shared.mailbox.lock().ok()?.events.pop_front()
    }
}
impl Drop for Runtime {
    fn drop(&mut self) {
        self.stop();
        if let Ok(mut m) = self.shared.mailbox.lock() {
            m.shutdown = true;
        }
        self.shared.wake.notify_one();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
fn publish(shared: &Shared, state: State, reason: impl Into<String>) {
    if let Ok(mut m) = shared.mailbox.lock() {
        let status = Status {
            state,
            reason: reason.into(),
        };
        if m.fault.is_some() && state != State::Stopped {
            return;
        }
        if state == State::Blocked {
            m.fault = Some(status.clone());
        }
        if m.status != status {
            if std::env::var_os("DCUO_COMBAT_TRACE").as_deref() == Some(std::ffi::OsStr::new("1")) {
                eprintln!("combat input: {:?}: {}", status.state, status.reason);
            }
            if !is_transient_wait_status(&status) {
                crate::combat_log::record(
                    "state",
                    format!("{:?}: {}", status.state, status.reason),
                );
            }
            m.status = status.clone();
            if m.events.len() == 32 {
                m.events.pop_front();
            }
            m.events.push_back(status);
        }
    }
}

fn is_transient_wait_status(status: &Status) -> bool {
    matches!(status.state, State::Armed | State::Executing)
        && matches!(
            status.reason.as_str(),
            "Waiting for a fresh capture; inputs inhibited"
                | "Waiting for a fresh ability cooldown confirmation"
                | "Waiting for fresh selected-target state; no new game actions"
                | "Waiting for a ready ability and hostile NPC in range"
                | "Waiting for ability readiness and target eligibility"
                | "Waiting for an observed empty target slot; automatic selection inhibited"
                | "Skipping timed-out target; waiting for another target"
        )
}
const PATROL_ELEVATION_DEBOUNCE: u8 = 2;

fn describe_target(snapshot: &Snapshot, target: Option<crate::combat::EntityKey>) -> String {
    let Some(key) = target else {
        return "target=none".into();
    };
    let Some(entity) = snapshot.entities.iter().find(|e| e.key == key) else {
        return format!("target=#{}", key.object_index);
    };
    let name = entity
        .name
        .as_ref()
        .map(|f| f.value.as_str())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or("unknown");
    let coords = match (&snapshot.player.position, &entity.position) {
        (Some(p), Some(e)) => {
            let d = (p.value.xyz[0] - e.value.xyz[0])
                .hypot(p.value.xyz[1] - e.value.xyz[1])
                .hypot(p.value.xyz[2] - e.value.xyz[2]);
            let dz = (p.value.xyz[2] - e.value.xyz[2]).abs();
            format!("dist={d:.0} dz={dz:.0}")
        }
        _ => "dist=? dz=?".into(),
    };
    let alive = match &entity.alive {
        Some(f) => format!("{}", f.value),
        None => "?".into(),
    };
    let hp = match &entity.health {
        Some(f) if f.value.is_finite() => format!("{:.0}%", (f.value * 100.0).clamp(0.0, 100.0)),
        _ => "?".into(),
    };
    let freshness = if Instant::now() >= snapshot.expires_at {
        " (stale)"
    } else {
        ""
    };
    format!(
        "target='{name}' (#{}) {coords} alive={alive} hp={hp}{freshness}",
        key.object_index
    )
}
fn authorization_change_reason(
    previous: Option<&(Config, Option<Binding>, InputMode)>,
    mode: InputMode,
    config: &Config,
    binding: Option<&Binding>,
) -> Option<&'static str> {
    let Some((old_config, old_binding, old_mode)) = previous else {
        return Some("initial");
    };
    if *old_mode != mode {
        return Some("mode");
    }
    if old_config != config {
        return Some("config");
    }
    match (old_binding.as_ref(), binding) {
        (None, None) => None,
        (Some(_), None) => Some("binding_none"),
        (None, Some(_)) => Some("binding_set"),
        (Some(a), Some(b)) if a == b => None,
        (Some(a), Some(b)) if a.pid != b.pid || a.process_start != b.process_start => {
            Some("binding_pid")
        }
        (Some(a), Some(b)) if a.session != b.session => Some("binding_session"),
        (Some(a), Some(b)) if a.world != b.world => Some("binding_world"),
        (Some(a), Some(b)) if a.owner != b.owner => Some("binding_owner"),
        (Some(a), Some(b)) if a.pawn != b.pawn => Some("binding_pawn"),
        (Some(a), Some(b)) if a.context_generation != b.context_generation => {
            Some("binding_context")
        }
        (Some(a), Some(b)) if a.build != b.build || a.profile != b.profile => {
            Some("binding_profile")
        }
        (Some(_), Some(_)) => Some("binding_changed"),
    }
}

fn trace_authorization_change(previous: Option<&Binding>, next: Option<&Binding>, config: bool) {
    if std::env::var_os("DCUO_COMBAT_TRACE").as_deref() != Some(std::ffi::OsStr::new("1")) {
        return;
    }
    match (previous, next) {
        (Some(a), Some(b)) => eprintln!(
            "combat authorization change: config={config} session={} world={} owner={} pawn={} context={} profile={}",
            a.session != b.session,
            a.world != b.world,
            a.owner != b.owner,
            a.pawn != b.pawn,
            a.context_generation != b.context_generation,
            a.profile != b.profile,
        ),
        _ => eprintln!(
            "combat authorization change: config={config} previous_snapshot={} next_snapshot={}",
            previous.is_some(),
            next.is_some()
        ),
    }
}
#[derive(Default)]
pub(super) struct Edge {
    ready: bool,
    previous: bool,
}
impl Edge {
    pub(super) fn update(&mut self, down: bool, released: bool) -> bool {
        if released {
            self.ready = true;
        }
        let fire = self.ready && down && !self.previous;
        self.previous = down;
        fire
    }
}
/// Never use Ctrl+Alt+Fn: X11 interprets it as a virtual-console switch.
pub(super) fn shortcut_chord(ctrl: bool, shift: bool, alt: bool) -> bool {
    ctrl && shift && !alt
}
/// Deliberately tighter than user-editable config: arbitrary desktop shortcuts
/// and text/menu keys cannot become combat inputs.
fn primitive_valid(action: &Action) -> Result<(), String> {
    if action.primitive != Primitive::Tap {
        return Err(
            "Holds/chords blocked: process-failure release contract not established".into(),
        );
    }
    if action.keys.len() != 1 || action.duration_ms != 0 {
        return Err("Tap requires an instantaneous paired press/release (duration 0)".into());
    }
    let k = action.keys[0].as_str();
    let allowed = match action.kind {
        ActionKind::Attack => matches!(k, "Mouse1" | "Mouse2"),
        ActionKind::Block => false, // A held block cannot be emulated as a tap.
        ActionKind::Dodge => matches!(k, "Space"),
        ActionKind::Ability(slot) => (1..=9).contains(&slot) && k == slot.to_string(),
    };
    if allowed {
        Ok(())
    } else {
        Err("Action/key combination has no supported combat contract".into())
    }
}
fn context_valid(update: &Update, now: Instant) -> Result<&Snapshot, String> {
    update.config.validate()?;
    if !update.config.enabled {
        return Err("Combat disabled".into());
    }
    let s = update
        .snapshot
        .as_ref()
        .ok_or("Combat snapshot unavailable")?;
    if s.capture_start > s.capture_end
        || s.capture_end > now
        || now >= s.expires_at
        || now.duration_since(s.capture_start) > Duration::from_millis(update.config.freshness_ms)
        || s.capture_end.duration_since(s.capture_start)
            > Duration::from_millis(update.config.maximum_skew_ms)
        || s.binding.pid == 0
        || s.binding.process_start == 0
        || s.binding.session == 0
        || s.binding.world == 0
        || s.binding.owner == 0
        || s.entities.len() > crate::combat::MAX_ENTITIES
        || s.player.actions.len() > crate::combat::MAX_RULES
        || s.binding.profile != crate::native::COMBAT_ACTION_PROFILE
        || s.binding.build != crate::native::PROFILE_ID
    {
        return Err("Stale or unsupported combat context".into());
    }
    let fresh = |at: Instant| {
        at >= s.capture_start
            && at <= s.capture_end
            && now.duration_since(at) <= Duration::from_millis(update.config.freshness_ms)
    };
    if !s
        .player
        .gameplay
        .as_ref()
        .is_some_and(|f| f.value && fresh(f.observed_at))
        || !s
            .player
            .alive
            .as_ref()
            .is_some_and(|f| f.value && fresh(f.observed_at))
        || !s
            .player
            .owner
            .as_ref()
            .is_some_and(|f| f.value == s.binding.owner && f.value != 0 && fresh(f.observed_at))
    {
        return Err("Gameplay/alive/owner context unknown or invalid".into());
    }
    Ok(s)
}
fn observed<'a, T>(
    field: &'a Option<crate::combat::Field<T>>,
    c: &Config,
    s: &Snapshot,
    now: Instant,
) -> Option<&'a T> {
    field
        .as_ref()
        .filter(|f| {
            f.observed_at >= s.capture_start
                && f.observed_at <= s.capture_end
                && now.duration_since(f.observed_at) <= Duration::from_millis(c.freshness_ms)
        })
        .map(|f| &f.value)
}
/// Arming needs a proven exact action contract, not a currently true rule
/// predicate. Known false cooldown/range/cue values may await future conditions;
/// unknown/stale contracts cannot authorize arming or dispatch.
fn arm_eligible(update: &Update, now: Instant) -> Result<(&Snapshot, &Action), String> {
    use crate::combat::Predicate;
    let s = context_valid(update, now)?;
    let c = &update.config;
    for r in c.rules.iter().filter(|r| r.enabled) {
        if primitive_valid(&r.action).is_err() {
            continue;
        }
        let mut proofs = s.player.actions.iter().filter(|p| {
            p.kind == r.action.kind && p.contract_revision == r.action.contract_revision
        });
        let Some(p) = proofs.next() else {
            continue;
        };
        if proofs.next().is_some()
            || p.action.as_ref() != Some(&r.action)
            || observed(&p.ready, c, s, now).is_none()
            || observed(&p.eligible, c, s, now).is_none()
            || (p.range.is_some() && observed(&p.range, c, s, now).is_none())
        {
            continue;
        }
        // Arming is permission to evaluate, not a cast request. A target may
        // enter/leave range while armed; only an intent with fresh target,
        // relationship and position proofs can reach the dispatch guard.
        if !r.action.targeted
            && (p.target.is_some() || observed(&p.targetless, c, s, now) != Some(&true))
        {
            continue;
        }
        match r.predicate {
            Predicate::Cue if observed(&p.cue, c, s, now).is_none() => continue,
            Predicate::HealthBelow(_)
                if !observed(&s.player.health, c, s, now)
                    .is_some_and(|v| v.is_finite() && (0.0..=1.0).contains(v)) =>
            {
                continue;
            }
            Predicate::TargetHostile if !r.action.targeted => continue,
            _ => {}
        }
        return Ok((s, &r.action));
    }
    Err("No enabled supported action has fresh exact action/context proof".into())
}
fn has_active_monster(
    config: &Config,
    snapshot: &Snapshot,
    now: Instant,
    excluded: &BTreeMap<crate::combat::EntityKey, Instant>,
) -> bool {
    if !config.enabled {
        return false;
    }
    let Some(origin) = observed(&snapshot.player.position, config, snapshot, now) else {
        return false;
    };
    if origin.frame == 0 || origin.world != snapshot.binding.world {
        return false;
    }
    let selected = snapshot.player.current_target.as_ref().map(|t| t.value);
    let effective_range = config
        .rules
        .iter()
        .filter(|r| r.enabled)
        .map(|r| r.hard_range.min(r.enter_range) - r.uncertainty)
        .fold(f64::NEG_INFINITY, f64::max);
    if !effective_range.is_finite() || effective_range <= 0.0 {
        return false;
    }
    snapshot.entities.iter().any(|entity| {
        if !config.auto_target && selected != Some(entity.key) {
            return false;
        }
        if excluded.get(&entity.key).is_some_and(|until| now < *until) {
            return false;
        }
        let fresh_true = |f| observed(f, config, snapshot, now) == Some(&true);
        if entity.world != snapshot.binding.world
            || !fresh_true(&entity.npc)
            || !fresh_true(&entity.membership)
            || !fresh_true(&entity.hostile)
            || !fresh_true(&entity.alive)
            || !fresh_true(&entity.targetable)
            || observed(&entity.classification, config, snapshot, now)
                != Some(&crate::combat::Classification::Monster)
            || !observed(&entity.health, config, snapshot, now)
                .is_some_and(|h| h.is_finite() && *h > 0.0)
        {
            return false;
        }
        let Some(pos) = observed(&entity.position, config, snapshot, now) else {
            return false;
        };
        if pos.frame != origin.frame
            || pos.world != origin.world
            || pos.xyz.iter().any(|v| !v.is_finite())
        {
            return false;
        }
        let distance = (origin.xyz[0] - pos.xyz[0])
            .hypot(origin.xyz[1] - pos.xyz[1])
            .hypot(origin.xyz[2] - pos.xyz[2]);
        distance.is_finite() && distance <= effective_range
    })
}
fn pending_intent<'a>(
    update: &'a Update,
    snapshot: &Snapshot,
    consumed: &BTreeMap<u64, u64>,
    now: Instant,
) -> Result<Option<&'a Intent>, String> {
    let Some(intent) = update.intent.as_ref().filter(|intent| {
        consumed
            .get(&intent.rule_id)
            .is_none_or(|sequence| intent.sequence > *sequence)
    }) else {
        // Delivered/failed requests are consumed. Their later expiry is not a
        // new failure and must not stop the armed cooldown-observation loop.
        return Ok(None);
    };
    intent.validate(&update.config, snapshot, now)?;
    primitive_valid(&intent.action)?;
    Ok(Some(intent))
}

#[cfg(test)]
fn armed_context<'a>(
    update: &'a Update,
    deadline: &mut Option<Instant>,
    now: Instant,
) -> Result<Option<&'a Snapshot>, String> {
    armed_context_with_gap(update, deadline, now, Duration::ZERO)
}
fn armed_context_with_gap<'a>(
    update: &'a Update,
    deadline: &mut Option<Instant>,
    now: Instant,
    gap: Duration,
) -> Result<Option<&'a Snapshot>, String> {
    if gap != Duration::ZERO
        && let Some(s) = &update.snapshot
    {
        // A failed optional ability/context capture is unknown, not evidence of
        // chat/death. Known unsafe values still stop immediately. Missing facts
        // never renew the last valid baseline and never permit a dispatch.
        if s.player.gameplay.as_ref().is_some_and(|f| !f.value) {
            return Err("Gameplay input suspended by chat, menu or cinematic state".into());
        }
        if s.player.alive.as_ref().is_some_and(|f| !f.value) {
            return Err("Controlled character is not alive".into());
        }
        if s.player
            .owner
            .as_ref()
            .is_some_and(|f| f.value != s.binding.owner)
        {
            return Err("Controlled character owner changed".into());
        }
        let missing = observed(&s.player.gameplay, &update.config, s, now).is_none()
            || observed(&s.player.alive, &update.config, s, now).is_none()
            || observed(&s.player.owner, &update.config, s, now).is_none();
        if missing && now < s.expires_at {
            crate::combat::base_valid(&update.config, s, now)?;
            if s.binding.build != crate::native::PROFILE_ID
                || s.binding.profile != crate::native::COMBAT_ACTION_PROFILE
            {
                return Err("Unsupported combat profile".into());
            }
            return if deadline.is_some_and(|until| now < until) {
                Ok(None)
            } else {
                Err("Fresh combat baseline unavailable".into())
            };
        }
    }
    let absent_or_old = update.snapshot.as_ref().is_none_or(|s| {
        gap != Duration::ZERO
            && (now >= s.expires_at
                || (s.capture_start <= now
                    && now.duration_since(s.capture_start)
                        > Duration::from_millis(update.config.freshness_ms)))
    });
    if absent_or_old {
        return if deadline.is_some_and(|deadline| now < deadline) {
            Ok(None) // No snapshot means no dispatch, even during this grace.
        } else {
            Err("Fresh combat observation unavailable".into())
        };
    }
    let snapshot = context_valid(update, now)?;
    *deadline = Some(if gap != Duration::ZERO {
        snapshot.capture_end + gap
    } else {
        snapshot
            .expires_at
            .min(snapshot.capture_start + Duration::from_millis(update.config.freshness_ms))
    });
    Ok(Some(snapshot))
}

const TARGET_TIMEOUT_BLACKLIST: Duration = Duration::from_secs(25);

#[derive(Clone, Copy)]
enum ConfirmationKind {
    Target(crate::combat::EntityKey),
    Cooldown(u8),
}
struct Confirmation {
    kind: ConfirmationKind,
    target: Option<crate::combat::EntityKey>,
    binding: Binding,
    sequence: u64,
    sent: Instant,
    deadline: Instant,
}
#[derive(Debug, PartialEq, Eq)]
enum ConfirmationProgress {
    Waiting,
    Confirmed,
    Replan(&'static str),
}
impl Confirmation {
    fn new(snapshot: &Snapshot, kind: ConfirmationKind, sent: Instant) -> Self {
        let target = match kind {
            ConfirmationKind::Target(key) => Some(key),
            ConfirmationKind::Cooldown(_) => None,
        };
        Self {
            kind,
            target,
            binding: snapshot.binding.clone(),
            sequence: snapshot.sequence,
            sent,
            deadline: sent + Duration::from_secs(2),
        }
    }
    fn new_cooldown(
        snapshot: &Snapshot,
        slot: u8,
        target: Option<crate::combat::EntityKey>,
        sent: Instant,
    ) -> Self {
        let mut confirmation = Self::new(snapshot, ConfirmationKind::Cooldown(slot), sent);
        confirmation.target = target;
        confirmation
    }
    fn check_deadline(&self, now: Instant) -> Result<(), String> {
        if self.requires_hold() && now >= self.deadline {
            return Err("Native postcondition timeout; execution stopped".into());
        }
        Ok(())
    }
    /// A target watch exists only after a validated Completed acknowledgement.
    /// No ability event or held input is pending in this case.
    fn requires_hold(&self) -> bool {
        matches!(self.kind, ConfirmationKind::Cooldown(_))
    }
    fn check(
        &self,
        config: &Config,
        snapshot: &Snapshot,
        now: Instant,
    ) -> Result<ConfirmationProgress, String> {
        self.check_deadline(now)?;
        if snapshot.binding != self.binding {
            return Err("Native postcondition session changed".into());
        }
        if snapshot.sequence <= self.sequence || snapshot.capture_start <= self.sent {
            return Ok(ConfirmationProgress::Waiting);
        }
        match self.kind {
            ConfirmationKind::Target(expected) => {
                let Some(current) = observed(&snapshot.player.target_state, config, snapshot, now)
                else {
                    return Ok(ConfirmationProgress::Waiting);
                };
                match current {
                    Some(key) => {
                        if observed(&snapshot.player.current_target, config, snapshot, now)
                            != Some(key)
                        {
                            return Ok(ConfirmationProgress::Waiting);
                        }
                        if *key == expected {
                            Ok(ConfirmationProgress::Confirmed)
                        } else {
                            Ok(ConfirmationProgress::Replan(
                                "Target selection changed; preserving the fresh selected target and cooling down",
                            ))
                        }
                    }
                    None if snapshot.player.current_target.is_none()
                        && now >= self.deadline
                        && snapshot.capture_start >= self.deadline =>
                    {
                        Ok(ConfirmationProgress::Replan(
                            "Target-selection confirmation timed out with a fresh empty target slot; cooling down before replanning",
                        ))
                    }
                    None => Ok(ConfirmationProgress::Waiting),
                }
            }
            ConfirmationKind::Cooldown(slot) => {
                let mut matches = snapshot
                    .player
                    .abilities
                    .iter()
                    .filter(|ability| ability.slot == slot);
                let Some(ability) = matches.next() else {
                    return Ok(ConfirmationProgress::Waiting);
                };
                if matches.next().is_some() {
                    return Err("Native cooldown confirmation ambiguous".into());
                }
                let Some(cooldown) = observed(&ability.cooldown_ms, config, snapshot, now) else {
                    return Ok(ConfirmationProgress::Waiting);
                };
                Ok(if *cooldown > 0 {
                    ConfirmationProgress::Confirmed
                } else {
                    ConfirmationProgress::Waiting
                })
            }
        }
    }
}

fn faulted(shared: &Shared) -> bool {
    shared
        .mailbox
        .lock()
        .map(|m| m.fault.is_some())
        .unwrap_or(true)
}
fn arm_request_current(
    shared: &Shared,
    generation: u64,
    epoch: u64,
    batch_cancelled: bool,
) -> bool {
    !batch_cancelled
        && !faulted(shared)
        && generation == cancellation_generation()
        && epoch == shared.arm_epoch.load(Ordering::Acquire)
}
fn accept_hotkey_reset(shared: &Shared, generation: u64, epoch: u64) -> Option<u64> {
    let mut mailbox = shared.mailbox.lock().ok()?;
    if mailbox.stop || mailbox.pause || generation != cancellation_generation() {
        return None;
    }
    let next = epoch.wrapping_add(1);
    shared
        .arm_epoch
        .compare_exchange(epoch, next, Ordering::AcqRel, Ordering::Acquire)
        .ok()?;
    mailbox.fault = None;
    mailbox.arm_request = None;
    Some(next)
}
const PHYSICAL_CONFLICT_WARN_AFTER: Duration = Duration::from_secs(15);
const PHYSICAL_CONFLICT_WARN_INTERVAL: Duration = Duration::from_secs(60);
const PHYSICAL_CONFLICT_MAX_GAP: Duration = Duration::from_secs(6);
const IDLE_ACTIVITY_OBSERVATION_GAP: Duration = Duration::from_secs(6);

fn observation_grace(experimental: bool, mode: InputMode, has_pending: bool) -> Duration {
    if !experimental {
        Duration::ZERO
    } else if mode == InputMode::Activity && !has_pending {
        IDLE_ACTIVITY_OBSERVATION_GAP
    } else {
        Duration::from_secs(2)
    }
}

#[derive(Default)]
struct ActionConflict {
    since: Option<Instant>,
    last_conflict: Option<Instant>,
    last_warn: Option<Instant>,
}

impl ActionConflict {
    fn record(&mut self, now: Instant) -> Option<(Duration, bool)> {
        if self
            .last_conflict
            .is_some_and(|last| now.saturating_duration_since(last) > PHYSICAL_CONFLICT_MAX_GAP)
        {
            *self = Self::default();
        }
        self.last_conflict = Some(now);
        let since = *self.since.get_or_insert(now);
        let elapsed = now.saturating_duration_since(since);
        if elapsed < PHYSICAL_CONFLICT_WARN_AFTER {
            return None;
        }
        let should_log = self.last_warn.is_none_or(|last| {
            now.saturating_duration_since(last) >= PHYSICAL_CONFLICT_WARN_INTERVAL
        });
        if should_log {
            self.last_warn = Some(now);
        }
        Some((elapsed, should_log))
    }
}

#[derive(Default)]
struct PhysicalConflictTracker {
    by_action: BTreeMap<&'static str, ActionConflict>,
}

impl PhysicalConflictTracker {
    fn reset(&mut self) {
        self.by_action.clear();
    }

    fn record_success(&mut self, action: &'static str) {
        // Clear only the matching action streak; e.g., a 30s activity check
        // does not clear a stuck movement key (W/A/S/D).
        self.by_action.remove(action);
    }

    /// Returns `Some((elapsed, should_log))` once conflicts for `action` repeat
    /// past `PHYSICAL_CONFLICT_WARN_AFTER`. `should_log` is throttled to
    /// `PHYSICAL_CONFLICT_WARN_INTERVAL` while `elapsed` stays active for UI status.
    fn record_conflict(&mut self, action: &'static str, now: Instant) -> Option<(Duration, bool)> {
        self.by_action.entry(action).or_default().record(now)
    }
}

fn is_physical_conflict(reason: &str) -> bool {
    reason.contains("physically held") || reason.contains("Physical ")
}

fn guard_log_tag(reason: &str) -> &'static str {
    // 0x4000000 is the brief post-cast gameplay lock seen during normal combat.
    if reason.ends_with("pawn flags 0x4000000") {
        "wait"
    } else {
        "guard"
    }
}

fn native_action_result(
    result: crate::native_bridge::NativeActionResult,
    dispatch_started: &mut bool,
    budget: &mut crate::command_budget::CommandBudget,
    action: &str,
) -> Option<String> {
    match result {
        crate::native_bridge::NativeActionResult::Completed => {
            if !cfg!(test) {
                crate::combat_log::record("ack", format!("{action} acknowledged by native helper"));
            }
            None
        }
        crate::native_bridge::NativeActionResult::Guarded(reason) => {
            *dispatch_started = false;
            // Only a typed no-invocation result may enter this branch. Text
            // matching can extend a wait, never authorize an action.
            let physical = is_physical_conflict(&reason);
            if physical {
                budget.physical_conflict(Instant::now());
            }
            if !cfg!(test) {
                let wait = if physical { " (2s input backoff)" } else { "" };
                let tag = guard_log_tag(&reason);
                crate::combat_log::record(tag, format!("{action} skipped{wait}: {reason}"));
            }
            Some(reason)
        }
    }
}

fn note_action_conflict(
    tracker: &mut PhysicalConflictTracker,
    action: &'static str,
    guarded: Option<&str>,
) -> Option<String> {
    match guarded {
        Some(reason) if is_physical_conflict(reason) => {
            if let Some((elapsed, should_log)) = tracker.record_conflict(action, Instant::now()) {
                if should_log && !cfg!(test) {
                    crate::combat_log::record(
                        "guard",
                        format!(
                            "physical input guard repeated over {}s: {reason}; check for a stuck key",
                            elapsed.as_secs()
                        ),
                    );
                }
                return Some(format!(
                    "Held key warning ({}s+): {reason}; check for a stuck key",
                    PHYSICAL_CONFLICT_WARN_AFTER.as_secs()
                ));
            }
            None
        }
        Some(_) => None,
        None => {
            tracker.record_success(action);
            None
        }
    }
}
fn guard_failure(confirmation_pending: bool, dispatch_started: bool) -> State {
    if confirmation_pending || dispatch_started {
        State::Blocked
    } else {
        State::CoolingDown
    }
}
fn recovery_slots(config: &Config) -> Result<Vec<wire::Slot>, String> {
    let mut slots = Vec::new();
    for rule in config.rules.iter().filter(|rule| rule.enabled) {
        let slot = match rule.action.kind {
            ActionKind::Ability(2) => wire::Slot::Two,
            ActionKind::Ability(3) => wire::Slot::Three,
            _ => return Err("Recovery supports only enabled ability slots 2/3".into()),
        };
        if !slots.contains(&slot) {
            slots.push(slot);
        }
    }
    if slots.is_empty() {
        return Err("Recovery requires an enabled ability slot".into());
    }
    Ok(slots)
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct RetiredHost {
    identity: wire::HostIdentity,
    restricted: bool,
}

impl RetiredHost {
    fn scope(self, mode: InputMode, config: &Config) -> Result<wire::RecoveryScope, String> {
        // A mode change cannot downgrade an interrupted combat session.
        if mode == InputMode::Combat {
            Ok(wire::RecoveryScope::Combat(recovery_slots(config)?))
        } else if self.restricted {
            Ok(wire::RecoveryScope::Noncombat)
        } else {
            Ok(wire::RecoveryScope::Combat(vec![
                wire::Slot::Two,
                wire::Slot::Three,
            ]))
        }
    }
}

fn preserve_retired_host(
    ticket: &mut Option<RetiredHost>,
    host: Option<(wire::HostIdentity, bool)>,
    uncertain: bool,
) {
    if uncertain && ticket.is_none() {
        *ticket = host.map(|(identity, restricted)| RetiredHost {
            identity,
            restricted,
        });
    }
}
fn recovery_waiting(next: Option<Instant>, now: Instant) -> bool {
    next.is_some_and(|next| now < next)
}
fn run(shared: Arc<Shared>) {
    let mut backend = match platform::Backend::new() {
        Ok(b) => b,
        Err(e) => {
            publish(&shared, State::Blocked, e);
            wait_shutdown(&shared);
            return;
        }
    };
    let mut current: Option<Update> = None;
    let mut binding: Option<Binding> = None;
    let mut config = None;
    let mut armed = false;
    let mut pending_arm: Option<Instant> = None;
    let mut lease: Option<Lease> = None;
    let mut consumed: BTreeMap<u64, u64> = BTreeMap::new();
    let mut context_deadline: Option<Instant> = None;
    let mut native: Option<crate::native_bridge::Client> = None;
    let mut pending: Option<Confirmation> = None;
    let mut retired_host: Option<RetiredHost> = None;
    let mut recovery_after: Option<Instant> = None;
    let mut recovery_fresh_after: Option<Instant> = None;
    let mut camp_return = CampReturn::default();
    let mut next_idle_check = Instant::now();
    let mut idle_camp_capture = None;
    let mut budget = crate::command_budget::CommandBudget::default();
    let mut tracked_camp: Option<Arc<CampAnchor>> = None;
    let mut tracked_patrol: Option<Arc<PatrolRoute>> = None;
    let mut patrol_index: usize = 0;
    let mut patrol_engaging: bool = false;
    let mut patrol_elevation_paused: bool = false;
    let mut patrol_elevation_strikes: u8 = 0;
    let mut patrol_elevation_last_sequence: Option<u64> = None;
    let mut patrol_watchdog = PatrolWatchdog::default();
    let mut patrol_hold_guard = PatrolHoldGuard::default();
    let mut skipped_expired_intent: Option<(u64, u64, Instant)> = None;
    let mut exit_flight_guard = ExitFlightGuard::default();
    let mut physical_conflict = PhysicalConflictTracker::default();
    let mut next_activity: Option<Instant> = None;
    let mut preflight_after: Option<Instant> = None;
    let mut preflight_sequence: Option<u64> = None;
    let mut timed_out_targets: BTreeMap<crate::combat::EntityKey, Instant> = BTreeMap::new();
    let mut deliberate_request = false;
    let mut arm_generation = cancellation_generation();
    let mut active_arm_epoch = shared.arm_epoch.load(Ordering::Acquire);
    loop {
        let (update, stop, pause, shutdown, request) = match shared.mailbox.lock() {
            Ok(mut m) => {
                let u = m.latest.take();
                let s = m.stop;
                m.stop = false;
                let p = m.pause;
                m.pause = false;
                (u, s, p, m.shutdown, m.arm_request.take())
            }
            Err(_) => break,
        };
        if shutdown {
            break;
        }
        if stop || pause {
            camp_return.heading.interrupt();
            physical_conflict.reset();
            if pending.as_ref().is_some_and(Confirmation::requires_hold) {
                if shared.experimental {
                    preserve_retired_host(
                        &mut retired_host,
                        native.as_ref().map(|client| client.recovery_identity()),
                        true,
                    );
                } else {
                    publish(
                        &shared,
                        State::Blocked,
                        "Native confirmation interrupted; explicit reset required",
                    );
                }
            }
            native = None;
            pending_arm = None;
            pending = None;
            preflight_after = None;
            preflight_sequence = None;
            if stop {
                timed_out_targets.clear();
            }
            deliberate_request = false;
            armed = false;
            lease = None;
            current = None;
            context_deadline = None;
            publish(
                &shared,
                if stop {
                    State::Stopped
                } else {
                    State::CoolingDown
                },
                if stop {
                    "Stopped; deliberate fresh arm required"
                } else {
                    "Inputs paused; waiting for fresh gameplay"
                },
            );
        }
        if let Some(u) = update {
            let fingerprint = Some((u.mode, u.config.clone()));
            // A failed optional capture does not establish a new session. Its
            // authorization epoch still cancels in-flight dispatch, and below
            // it inhibits all input until fresh same-context evidence returns.
            let next_binding = u
                .snapshot
                .as_ref()
                .map(|s| s.binding.clone())
                .or_else(|| binding.clone());
            if config != fingerprint || binding != next_binding {
                if pending.as_ref().is_some_and(Confirmation::requires_hold) {
                    if shared.experimental {
                        preserve_retired_host(
                            &mut retired_host,
                            native.as_ref().map(|client| client.recovery_identity()),
                            true,
                        );
                    } else {
                        publish(
                            &shared,
                            State::Blocked,
                            "Native confirmation interrupted; explicit reset required",
                        );
                    }
                }
                native = None;
                trace_authorization_change(
                    binding.as_ref(),
                    next_binding.as_ref(),
                    config != fingerprint,
                );
                if armed || binding.is_some() {
                    pending_arm = None;
                    deliberate_request = false;
                }
                if binding != next_binding {
                    timed_out_targets.clear();
                }
                physical_conflict.reset();
                pending = None;
                preflight_after = None;
                preflight_sequence = None;
                armed = false;
                lease = None;
                consumed.clear();
                context_deadline = None;
                if !stop {
                    publish(
                        &shared,
                        if shared.experimental {
                            State::CoolingDown
                        } else {
                            State::Disarmed
                        },
                        "Configuration or session changed; waiting for fresh gameplay",
                    );
                }
            }
            config = fingerprint;
            binding = next_binding;
            current = Some(u);
        }
        if let Some((deadline, generation, request_epoch)) = request
            && arm_request_current(&shared, generation, request_epoch, stop || pause)
            && !armed
        {
            pending_arm = Some(deadline);
            arm_generation = generation;
            active_arm_epoch = request_epoch;
            deliberate_request = true;
            shared.stop.store(false, Ordering::Release);
            publish(
                &shared,
                State::Disarmed,
                "Arm requested; waiting for fresh validated gameplay",
            );
        }
        if pending_arm.is_some()
            && (arm_generation != cancellation_generation()
                || active_arm_epoch != shared.arm_epoch.load(Ordering::Acquire))
        {
            pending_arm = None;
            deliberate_request = false;
        }
        match backend.hotkeys() {
            Ok((_, true)) => {
                emergency_stop();
                shared.stop.store(true, Ordering::Release);
                if pending.as_ref().is_some_and(Confirmation::requires_hold) {
                    if shared.experimental {
                        preserve_retired_host(
                            &mut retired_host,
                            native.as_ref().map(|client| client.recovery_identity()),
                            true,
                        );
                    } else {
                        publish(
                            &shared,
                            State::Blocked,
                            "Native confirmation interrupted; explicit reset required",
                        );
                    }
                }
                pending_arm = None;
                pending = None;
                deliberate_request = false;
                armed = false;
                lease = None;
                current = None;
                context_deadline = None;
                native = None;
                physical_conflict.reset();
                publish(&shared, State::Stopped, "Emergency Stop");
            }
            Ok((true, false)) if !armed && !stop && !pause => {
                let hotkey_epoch = shared.arm_epoch.load(Ordering::Acquire);
                let hotkey_generation = cancellation_generation();
                let focused = binding
                    .as_ref()
                    .ok_or_else(|| "Combat snapshot unavailable".to_string())
                    .and_then(|binding| backend.validate(binding, shared.experimental));
                match focused {
                    Ok(()) => {
                        let Some(epoch) =
                            accept_hotkey_reset(&shared, hotkey_generation, hotkey_epoch)
                        else {
                            pending_arm = None;
                            continue;
                        };
                        active_arm_epoch = epoch;
                        pending_arm = Some(Instant::now() + Duration::from_secs(2));
                        deliberate_request = false;
                        arm_generation = hotkey_generation;
                        publish(
                            &shared,
                            State::Disarmed,
                            "Arm requested; release the shortcut",
                        );
                    }
                    Err(e) => {
                        pending_arm = None;
                        publish(&shared, State::CoolingDown, e);
                    }
                }
            }
            Err(e) => {
                let uncertain = pending.as_ref().is_some_and(Confirmation::requires_hold);
                if shared.experimental {
                    preserve_retired_host(
                        &mut retired_host,
                        native.as_ref().map(|client| client.recovery_identity()),
                        uncertain,
                    );
                }
                let failure = if retired_host.is_some() {
                    State::CoolingDown
                } else {
                    guard_failure(uncertain, false)
                };
                pending_arm = None;
                pending = None;
                deliberate_request = false;
                native = None;
                armed = false;
                lease = None;
                publish(&shared, failure, e);
            }
            _ => {}
        }
        if let Some(deadline) = pending_arm {
            let focused = binding
                .as_ref()
                .ok_or_else(|| "Game binding unavailable".to_string())
                .and_then(|binding| backend.validate(binding, shared.experimental));
            if Instant::now() >= deadline {
                pending_arm = None;
                publish(
                    &shared,
                    State::CoolingDown,
                    "Waiting for valid gameplay before the next arm attempt",
                );
            } else if let Err(error) = focused {
                if !deliberate_request {
                    pending_arm = None;
                }
                publish(&shared, State::Disarmed, format!("Waiting to arm: {error}"));
            } else if deliberate_request || backend.arm_released().unwrap_or(false) {
                let result = current
                    .as_ref()
                    .ok_or_else(|| "Combat snapshot unavailable".to_string())
                    .and_then(|u| {
                        if faulted(&shared) {
                            pending_arm = None;
                            return Err("Native result requires explicit reset".into());
                        }
                        if !crate::native_game::PAIR_LIFETIME_PROVEN && !shared.experimental {
                            return Err(
                                "Native activation blocked: lifetime/release contract unvalidated"
                                    .into(),
                            );
                        }
                        let s = if u.mode != InputMode::Combat {
                            context_valid(u, Instant::now())?
                        } else {
                            let (s, action) = arm_eligible(u, Instant::now())?;
                            backend.supported(action)?;
                            if shared.experimental
                                && !matches!(action.kind, ActionKind::Ability(2 | 3))
                            {
                                pending_arm = None;
                                return Err(
                                    "Native combat currently supports ability slots 2/3".into()
                                );
                            }
                            s
                        };
                        backend.validate(&s.binding, shared.experimental)?;
                        if recovery_fresh_after.is_some_and(|after| s.capture_start <= after) {
                            return Err("Waiting for a newer capture after native recovery".into());
                        }
                        if retired_host.is_some()
                            && recovery_waiting(recovery_after, Instant::now())
                        {
                            return Err("Waiting for native recovery cooldown".into());
                        }
                        if native.is_none() {
                            shared.stop.store(false, Ordering::Release);
                            publish(
                                &shared,
                                State::Disarmed,
                                "Starting native bridge; no events requested",
                            );
                            let connect = if u.mode == InputMode::Camp {
                                crate::native_bridge::Client::connect_camp
                            } else if u.mode == InputMode::Activity {
                                crate::native_bridge::Client::connect_activity
                            } else if shared.experimental {
                                crate::native_bridge::Client::connect_experimental
                            } else {
                                crate::native_bridge::Client::connect
                            };
                            let client = connect(&s.binding, || {
                                if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                    emergency_stop();
                                    shared.stop.store(true, Ordering::Release);
                                }
                                shared.stop.load(Ordering::Acquire)
                                    || Instant::now() >= deadline
                                    || shared.arm_epoch.load(Ordering::Acquire) != active_arm_epoch
                                    || arm_generation != cancellation_generation()
                                    || backend.validate(&s.binding, shared.experimental).is_err()
                            })
                            .inspect_err(|_| {
                                pending_arm = None;
                                deliberate_request = false;
                            })?;
                            native = Some(client);
                            return Err(
                                "Native bridge ready; waiting for a fresh observation".into()
                            );
                        }
                        if let Some(retired) = retired_host {
                            let now = Instant::now();
                            if recovery_waiting(recovery_after, now) {
                                return Err("Waiting for native recovery cooldown".into());
                            }
                            recovery_after = Some(now + Duration::from_secs(1));
                            let scope = retired.scope(u.mode, &u.config)?;
                            let epoch = shared.authorization_epoch.load(Ordering::Acquire);
                            let outcome = native
                                .as_mut()
                                .ok_or("Recovery bridge unavailable")?
                                .recover(&s.binding, retired.identity, scope, || {
                                    if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                        emergency_stop();
                                        shared.stop.store(true, Ordering::Release);
                                    }
                                    if shared.stop.load(Ordering::Acquire) {
                                        Some("stop_flag")
                                    } else if Instant::now() >= deadline {
                                        Some("deadline")
                                    } else if shared.arm_epoch.load(Ordering::Acquire)
                                        != active_arm_epoch
                                    {
                                        Some("arm_epoch")
                                    } else if arm_generation != cancellation_generation() {
                                        Some("arm_generation")
                                    } else if shared.authorization_epoch.load(Ordering::Acquire)
                                        != epoch
                                    {
                                        Some("authorization_epoch")
                                    } else if backend
                                        .validate(&s.binding, shared.experimental)
                                        .is_err()
                                    {
                                        Some("validate_err")
                                    } else {
                                        None
                                    }
                                });
                            match outcome {
                                Ok(crate::native_bridge::NativeActionResult::Completed) => {
                                    retired_host = None;
                                    recovery_fresh_after = Some(Instant::now());
                                    if native
                                        .as_ref()
                                        .is_some_and(|client| client.needs_reconnect())
                                    {
                                        native = None;
                                    }
                                    return Err(
                                        "Native recovery proven; waiting for a fresh observation"
                                            .into(),
                                    );
                                }
                                Ok(crate::native_bridge::NativeActionResult::Guarded(reason)) => {
                                    // Expiry may have published Stop while
                                    // draining this read-only result. Replace
                                    // that revoked helper instead of waiting
                                    // through the whole arm deadline.
                                    if native
                                        .as_ref()
                                        .is_some_and(|client| client.needs_reconnect())
                                    {
                                        native = None;
                                    }
                                    return Err(format!("Native recovery waiting: {reason}"));
                                }
                                Err(error) => {
                                    native = None;
                                    return Err(format!(
                                        "Native recovery observation unavailable: {error}"
                                    ));
                                }
                            }
                        }
                        if u.mode != InputMode::Combat {
                            Ok(None) // Leave Broker available between activity and Camp steps.
                        } else {
                            reserve(Owner::Combat).map(Some)
                        }
                    });
                match result {
                    Ok(l) => {
                        pending_arm = None;
                        lease = l;
                        armed = true;
                        deliberate_request = false;
                        shared.stop.store(false, Ordering::Release);
                        publish(&shared, State::Armed, "Armed");
                    }
                    Err(e) => {
                        armed = false;
                        lease = None;
                        // A failed capture at key release is not a new arm
                        // request. Wait only within this deliberate request's
                        // original two-second deadline for fresh exact proof.
                        if pending_arm.is_some() {
                            publish(
                                &shared,
                                // Keep this bounded arm attempt alive. A
                                // CoolingDown status makes CombatView pause
                                // and discard the newly connected helper.
                                State::Disarmed,
                                format!("Waiting to arm: {e}"),
                            );
                        } else {
                            publish(
                                &shared,
                                if faulted(&shared) {
                                    State::Blocked
                                } else {
                                    State::CoolingDown
                                },
                                e,
                            );
                        }
                    }
                }
            }
        }
        if armed {
            let confirmation_pending = pending.as_ref().is_some_and(Confirmation::requires_hold);
            let mut dispatch_started = false;
            let valid: Result<(), String> = current
                .as_ref()
                .ok_or_else(|| "Observation unavailable".into())
                .and_then(|u| {
                    if lease.as_ref().is_some_and(Lease::cancelled)
                        || shared.stop.load(Ordering::Acquire)
                        || shared.arm_epoch.load(Ordering::Acquire) != active_arm_epoch
                        || arm_generation != cancellation_generation()
                    {
                        return Err("Stop requested".into());
                    }
                    // Keep polling emergency Stop, but avoid process-map and window
                    // discovery on every 10 ms tick when no action can be sent.
                    let now = Instant::now();
                    let idle = u.mode == InputMode::Activity || (u.mode == InputMode::Camp
                        && u.snapshot.as_ref().is_some_and(|s| Some(s.capture_start) == idle_camp_capture));
                    if idle
                        && pending.is_none()
                        && next_activity.is_some_and(|due| now < due)
                        && native.as_ref().is_some_and(|client| !client.needs_reconnect())
                        && now < next_idle_check
                    {
                        return Ok(());
                    }
                    backend.validate(
                        binding.as_ref().ok_or("Game binding unavailable")?,
                        shared.experimental,
                    )?;
                    next_idle_check = now + Duration::from_millis(100);
                    idle_camp_capture = None;
                    if let Some(confirmation) = &pending {
                        confirmation.check_deadline(Instant::now())?;
                    }
                    // Arming proved an exact action contract. While armed,
                    // ordinary target/cooldown gaps inhibit new intents without
                    // discarding that arm. Each pending intent still needs all
                    // fresh action/target proofs and synchronous revalidation.
                    let Some(s) = armed_context_with_gap(
                        u,
                        &mut context_deadline,
                        Instant::now(),
                        observation_grace(shared.experimental, u.mode, pending.is_some()),
                    )?
                    else {
                        publish(
                            &shared,
                            if pending.is_some() {
                                State::Executing
                            } else {
                                State::Armed
                            },
                            "Waiting for a fresh capture; inputs inhibited",
                        );
                        return Ok(());
                    };
                    if let Some(confirmation) = &pending {
                        match confirmation.check(&u.config, s, Instant::now())? {
                            ConfirmationProgress::Replan(reason) => {
                                pending = None;
                                preflight_after =
                                    Some(Instant::now() + Duration::from_millis(400));
                                preflight_sequence = Some(s.sequence);
                                publish(&shared, State::Armed, reason);
                                return Ok(());
                            }
                            ConfirmationProgress::Waiting => {
                                publish(&shared, State::Executing, if confirmation.requires_hold() {
                                    "Waiting for a fresh ability cooldown confirmation"
                                } else {
                                    "Waiting for fresh selected-target state; no new game actions"
                                });
                            }
                            ConfirmationProgress::Confirmed => {
                            let reason = match confirmation.kind {
                                ConfirmationKind::Cooldown(slot) => {
                                    patrol_hold_guard.record_progress(Instant::now());
                                    format!("Confirmed native slot {slot} cooldown")
                                }
                                ConfirmationKind::Target(_) => {
                                    patrol_hold_guard.record_progress(Instant::now());
                                    "Confirmed native hostile target selection".into()
                                }
                            };
                            pending = None;
                            publish(&shared, State::Armed, reason);
                            }
                        }
                        return Ok(());
                    }
                    // Stop revokes every permission, even if the action reply
                    // arrived late. Finish any pending confirmation above, then
                    // retire this helper before considering another intent.
                    if native.as_ref().is_some_and(|client| client.needs_reconnect()) {
                        return Err("Native helper stopped; waiting for verified recovery".into());
                    }
                    // Never delay cancellation, recovery or pending confirmations.
                    // Re-evaluate the latest snapshot rather than queueing work.
                    let command_ready = budget.ready(Instant::now());
                    let activity_due = shared.experimental && next_activity.is_none_or(|until| Instant::now() >= until);
                    if activity_due && command_ready {
                        let temporary;
                        let l = if u.mode != InputMode::Combat {
                            let Ok(reservation) = reserve(Owner::Combat) else {
                                next_activity = Some(Instant::now() + Duration::from_secs(1));
                                return Ok(());
                            };
                            temporary = reservation;
                            &temporary
                        } else {
                            lease.as_ref().ok_or("Input lease missing")?
                        };
                        let activity_deadline = s
                            .expires_at
                            .min(s.capture_start + Duration::from_millis(u.config.freshness_ms));
                        let epoch = shared.authorization_epoch.load(Ordering::Acquire);
                        let mailbox = shared.mailbox.lock().map_err(|_| "Input mailbox fault")?;
                        if mailbox.stop || mailbox.pause || mailbox.shutdown {
                            return Err("Native activity stopped before dispatch".into());
                        }
                        let mut defer_activity: Option<&str> = None;
                        if let Some(latest) = &mailbox.latest {
                            let Some(snapshot) = latest.snapshot.as_ref() else {
                                defer_activity = Some("Activity observation unavailable");
                                // Defer without tearing down the bridge; the next loop tick
                                // will pick up the latest mailbox update.
                                drop(mailbox);
                                next_activity = Some(Instant::now() + Duration::from_secs(1));
                                publish(
                                    &shared,
                                    State::Armed,
                                    format!(
                                        "Deferred native activity ({})",
                                        defer_activity.unwrap_or("context pending")
                                    ),
                                );
                                return Ok(());
                            };
                            if latest.mode != u.mode || latest.config != u.config
                                || snapshot.binding != s.binding
                                || snapshot.sequence < s.sequence
                            {
                                defer_activity = Some("Native activity authorization changed");
                            } else {
                                let mut deadline = None;
                                if armed_context_with_gap(
                                    latest,
                                    &mut deadline,
                                    Instant::now(),
                                    Duration::ZERO,
                                )?
                                .is_none()
                                {
                                    defer_activity = Some("Fresh native activity context unavailable");
                                }
                            }
                        }
                        drop(mailbox);
                        if let Some(reason) = defer_activity {
                            next_activity = Some(Instant::now() + Duration::from_secs(1));
                            publish(
                                &shared,
                                State::Armed,
                                format!("Deferred native activity ({reason})"),
                            );
                            return Ok(());
                        }
                        publish(
                            &shared,
                            State::Executing,
                            "Recording native activity to keep the character active",
                        );
                        let client = native.as_mut().ok_or("Native activity bridge unavailable")?;
                        budget.charge(Instant::now());
                        dispatch_started = true;
                        let outcome = client
                            .activity(&s.binding, activity_deadline, || {
                                if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                    emergency_stop();
                                    shared.stop.store(true, Ordering::Release);
                                }
                                if shared.stop.load(Ordering::Acquire) {
                                    Some("stop_flag")
                                } else if l.cancelled() {
                                    Some("lease_cancelled")
                                } else if shared.arm_epoch.load(Ordering::Acquire)
                                    != active_arm_epoch
                                {
                                    Some("arm_epoch")
                                } else if arm_generation != cancellation_generation() {
                                    Some("arm_generation")
                                } else if shared.authorization_epoch.load(Ordering::Acquire)
                                    != epoch
                                {
                                    Some("authorization_epoch")
                                } else if backend
                                    .validate(&s.binding, shared.experimental)
                                    .is_err()
                                {
                                    Some("validate_err")
                                } else {
                                    None
                                }
                            })?;
                        let deferred = native_action_result(outcome, &mut dispatch_started, &mut budget, "activity");
                        let warning = note_action_conflict(
                            &mut physical_conflict,
                            "activity",
                            deferred.as_deref(),
                        );
                        if client.needs_reconnect() {
                            return Err(format!("Native activity helper stopped: {}", deferred.as_deref().unwrap_or("activity confirmed")));
                        }
                        if let Some(reason) = deferred {
                            next_activity = Some(Instant::now() + Duration::from_secs(3));
                            publish(
                                &shared,
                                State::Armed,
                                warning.unwrap_or_else(|| format!("Deferred native activity ({reason})")),
                            );
                            return Ok(());
                        }
                        next_activity = Some(Instant::now() + Duration::from_secs(30));
                        publish(
                            &shared,
                            State::Armed,
                            "Native activity confirmed",
                        );
                        return Ok(());
                    }
                    if u.mode == InputMode::Activity { return Ok(()); }
                    let (camp_anchor, patrol_route) = {
                        let m = shared.mailbox.lock().map_err(|_| "Input mailbox fault")?;
                        (m.camp.clone(), m.patrol.clone())
                    };
                    let move_target: Option<(&CampAnchor, Option<Arc<PatrolRoute>>)> =
                        if let Some(ref route) = patrol_route {
                            if tracked_patrol
                                .as_ref()
                                .is_none_or(|old| !Arc::ptr_eq(old, route))
                            {
                                camp_return = CampReturn::default();
                                patrol_watchdog.reset();
                                patrol_hold_guard.reset();
                                patrol_elevation_paused = false;
                                patrol_elevation_strikes = 0;
                                patrol_elevation_last_sequence = None;
                                exit_flight_guard.reset();
                                patrol_index = route.start_index.min(1);
                                tracked_patrol = Some(route.clone());
                            }
                            tracked_camp = None;
                            Some((&route.points[patrol_index], Some(route.clone())))
                        } else if let Some(ref anchor) = camp_anchor {
                            if tracked_camp
                                .as_ref()
                                .is_none_or(|old| !Arc::ptr_eq(old, anchor))
                            {
                                camp_return = CampReturn::default();
                                exit_flight_guard.reset();
                                tracked_camp = Some(anchor.clone());
                            }
                            patrol_watchdog.reset();
                            patrol_hold_guard.reset();
                            patrol_elevation_paused = false;
                            patrol_elevation_strikes = 0;
                            patrol_elevation_last_sequence = None;
                            tracked_patrol = None;
                            Some((anchor, None))
                        } else {
                            patrol_watchdog.reset();
                            patrol_hold_guard.reset();
                            patrol_elevation_paused = false;
                            patrol_elevation_strikes = 0;
                            patrol_elevation_last_sequence = None;
                            exit_flight_guard.reset();
                            tracked_camp = None;
                            tracked_patrol = None;
                            None
                        };
                    let mut deferred_move: Option<(&CampAnchor, Option<Arc<PatrolRoute>>, f64)> = None;
                    if let Some((anchor, active_patrol)) = move_target {
                        let is_patrol = active_patrol.is_some();
                        let label = PatrolRoute::label(patrol_index);
                        let now = Instant::now();
                        let decision = if anchor.binding != s.binding {
                            CampDecision::Clear
                        } else if let Some(pos) = observed(&s.player.position, &u.config, s, now) {
                            if is_patrol {
                                anchor.decision_with_limits(
                                    pos,
                                    true,
                                    f64::INFINITY,
                                    f64::INFINITY,
                                )
                            } else {
                                anchor.decision(pos, camp_return.active())
                            }
                        } else {
                            CampDecision::Wait
                        };
                        match decision {
                            CampDecision::Clear => {
                                if let Ok(mut m) = shared.mailbox.lock() {
                                    if let Some(ref route) = active_patrol {
                                        if m.patrol
                                            .as_ref()
                                            .is_some_and(|active| Arc::ptr_eq(active, route))
                                        {
                                            m.patrol = None;
                                        }
                                    } else if let Some(ref camp) = camp_anchor
                                        && m.camp
                                            .as_ref()
                                            .is_some_and(|active| Arc::ptr_eq(active, camp))
                                    {
                                        m.camp = None;
                                    }
                                }
                                if is_patrol {
                                    crate::combat_log::record("patrol", "Cleared after binding change or excessive distance");
                                    if u.mode == InputMode::Camp {
                                        return Err("Patrol cleared; returning to anti-away".into());
                                    }
                                } else {
                                    crate::combat_log::record("camp", "Cleared after binding change or excessive distance");
                                    if u.mode == InputMode::Camp {
                                        return Err("Camp cleared; returning to anti-away".into());
                                    }
                                }
                            }
                            CampDecision::Arrived(drift) => {
                                camp_return = CampReturn::default();
                                patrol_watchdog.reset();
                                patrol_hold_guard.reset();
                                patrol_engaging = false;
                                if is_patrol {
                                    let next_index = 1 - patrol_index;
                                    let next_label = PatrolRoute::label(next_index);
                                    patrol_index = next_index;
                                    if let Ok(mut m) = shared.mailbox.lock() {
                                        m.patrol_target = next_index;
                                    }
                                    crate::combat_log::record("patrol", format!("reached {label} ({drift:.0}u); heading to {next_label}"));
                                    publish(&shared, State::Armed, format!("Patrol reached {label} ({drift:.0}u); heading to {next_label}"));
                                } else {
                                    crate::combat_log::record("camp", format!("arrived ({drift:.0}u)"));
                                    publish(&shared, State::Armed, format!("Returned to camp ({drift:.0}u)"));
                                }
                            }
                            CampDecision::Move(drift) if shared.experimental => {
                                deferred_move = Some((anchor, active_patrol, drift));
                            }
                            CampDecision::Wait => idle_camp_capture = Some(s.capture_start),
                            _ => {}
                        }
                    }
                    let has_move = deferred_move.is_some();
                    let patrol_pending = deferred_move
                        .as_ref()
                        .is_some_and(|(_, p, _)| p.is_some());
                    let monster_in_range = patrol_pending && u.mode == InputMode::Combat && {
                        let now = Instant::now();
                        timed_out_targets.retain(|_, until| *until > now);
                        has_active_monster(&u.config, s, now, &timed_out_targets)
                    };
                    let hold_now = Instant::now();
                    let patrol_engaged = if patrol_pending && u.mode == InputMode::Combat {
                        match patrol_hold_guard.observe_monster(hold_now, monster_in_range) {
                            HoldDecision::Hold { entered } => {
                                patrol_elevation_strikes = 0;
                                patrol_elevation_last_sequence = None;
                                if entered || !patrol_engaging {
                                    patrol_engaging = true;
                                    camp_return = CampReturn::default();
                                    patrol_watchdog.pause();
                                    crate::combat_log::record(
                                        "patrol",
                                        "holding for hostile monster in range",
                                    );
                                }
                                true
                            }
                            HoldDecision::Release => {
                                if patrol_engaging {
                                    patrol_engaging = false;
                                    let target_label = PatrolRoute::label(patrol_index);
                                    if monster_in_range {
                                        crate::combat_log::record(
                                            "patrol",
                                            format!(
                                                "no combat progress for {}s while holding for hostile monster; resuming toward {target_label}",
                                                PATROL_MAX_HOLD_WITHOUT_ACTION.as_secs()
                                            ),
                                        );
                                    } else {
                                        crate::combat_log::record(
                                            "patrol",
                                            format!(
                                                "monster cleared; resuming toward {target_label}"
                                            ),
                                        );
                                    }
                                }
                                false
                            }
                            HoldDecision::Cooldown => {
                                patrol_engaging = false;
                                false
                            }
                        }
                    } else {
                        if tracked_patrol.is_none() || u.mode != InputMode::Combat {
                            patrol_hold_guard.reset();
                            patrol_engaging = false;
                        }
                        false
                    };
                    let patrol_can_move = patrol_pending && !patrol_engaged;
                    let combat_run = !patrol_pending;
                    let mut run_move = || -> Result<(), String> {
                        if let Some((anchor, active_patrol, drift)) = deferred_move.take() {
                            let is_patrol = active_patrol.is_some();
                            let label = PatrolRoute::label(patrol_index);
                            let now = Instant::now();
                            let pos = s.player.position.as_ref().ok_or("Movement position missing")?;
                            // Fail closed before sending horizontal movement when outside the route
                            // elevation envelope (until Snapshot exposes flight state directly, this
                            // intentionally pauses rather than invoking move_step while far off-plane).
                            if let Some(ref route) = active_patrol {
                                let vdrift = route.elevation_offset(pos.value.xyz[2]);
                                if !vdrift.is_finite() || vdrift > PatrolRoute::MAX_VERTICAL_DRIFT {
                                    camp_return.pause_stall(now);
                                    patrol_watchdog.pause();
                                    if patrol_elevation_last_sequence != Some(s.sequence) {
                                        patrol_elevation_last_sequence = Some(s.sequence);
                                        patrol_elevation_strikes =
                                            patrol_elevation_strikes.saturating_add(1);
                                    }
                                    if patrol_elevation_strikes >= PATROL_ELEVATION_DEBOUNCE {
                                        if !patrol_elevation_paused {
                                            patrol_elevation_paused = true;
                                            let low =
                                                route.points[0].xyz[2].min(route.points[1].xyz[2]);
                                            let high =
                                                route.points[0].xyz[2].max(route.points[1].xyz[2]);
                                            crate::combat_log::record(
                                                "patrol",
                                                format!(
                                                    "paused: vertical drift {vdrift:.0}u outside route z=[{low:.0}, {high:.0}] (player z={:.0}); return to route elevation to resume",
                                                    pos.value.xyz[2]
                                                ),
                                            );
                                        }
                                        publish(
                                            &shared,
                                            State::Armed,
                                            format!(
                                                "Patrol paused: {vdrift:.0}u outside route elevation (z={:.0}); return to route elevation to resume",
                                                pos.value.xyz[2]
                                            ),
                                        );
                                    }
                                    return Ok(());
                                }
                                patrol_elevation_strikes = 0;
                                patrol_elevation_last_sequence = None;
                                if patrol_elevation_paused {
                                    patrol_elevation_paused = false;
                                    crate::combat_log::record(
                                        "patrol",
                                        format!(
                                            "returned to route elevation (z={:.0}); resuming",
                                            pos.value.xyz[2]
                                        ),
                                    );
                                }
                            }
                            if !camp_return.active() {
                                if is_patrol {
                                    crate::combat_log::record(
                                        "patrol",
                                        format!(
                                            "moving to {label} from {drift:.0}u (z={:.0})",
                                            pos.value.xyz[2]
                                        ),
                                    );
                                } else {
                                    crate::combat_log::record("camp", format!("returning from {drift:.0}u"));
                                }
                            }
                            if is_patrol {
                                if patrol_watchdog.waiting_cooldown_at(now, pos.value.xyz) {
                                    idle_camp_capture = Some(s.capture_start);
                                    return Ok(());
                                }
                                if patrol_watchdog.observe(now, pos.value.xyz) {
                                    let bias_deg =
                                        f64::from(camp_return.heading.bias) * 360.0 / 65536.0;
                                    camp_return = CampReturn::default();
                                    let paused = patrol_watchdog.record_redirect(now, pos.value.xyz);
                                    if paused {
                                        let stalls = patrol_watchdog.consecutive_stalls();
                                        crate::combat_log::record(
                                            "patrol",
                                            format!(
                                                "stuck repeatedly near {label} ({drift:.0}u, pos=({:.0},{:.0},{:.0}), bias={bias_deg:.1}deg, stalls={stalls}); pausing for {}s or until moved",
                                                pos.value.xyz[0],
                                                pos.value.xyz[1],
                                                pos.value.xyz[2],
                                                PATROL_STUCK_PAUSE.as_secs()
                                            ),
                                        );
                                        publish(
                                            &shared,
                                            State::Armed,
                                            format!(
                                                "Patrol paused: stuck after {stalls} stalls; waiting {}s or to move",
                                                PATROL_STUCK_PAUSE.as_secs()
                                            ),
                                        );
                                    } else {
                                        let next_index = 1 - patrol_index;
                                        let next_label = PatrolRoute::label(next_index);
                                        patrol_index = next_index;
                                        if let Ok(mut m) = shared.mailbox.lock() {
                                            m.patrol_target = next_index;
                                        }
                                        crate::combat_log::record(
                                            "patrol",
                                            format!(
                                                "stationary too long near {label} ({drift:.0}u, pos=({:.0},{:.0},{:.0}), bias={bias_deg:.1}deg); forcing return to {next_label}",
                                                pos.value.xyz[0], pos.value.xyz[1], pos.value.xyz[2]
                                            ),
                                        );
                                        publish(
                                            &shared,
                                            State::Armed,
                                            format!("Patrol stuck; forcing return to {next_label}"),
                                        );
                                    }
                                    return Ok(());
                                }
                            }
                            let offset = [anchor.xyz[0] - pos.value.xyz[0], anchor.xyz[1] - pos.value.xyz[1]];
                            if camp_return.heading.observe(s.capture_start, offset) {
                                let bias_deg =
                                    f64::from(camp_return.heading.bias) * 360.0 / 65536.0;
                                crate::combat_log::record(
                                    if is_patrol { "patrol" } else { "camp" },
                                    format!(
                                        "Adjusted movement heading after consistent displacement (bias={bias_deg:.1}deg, pos=({:.0},{:.0},{:.0}))",
                                        pos.value.xyz[0], pos.value.xyz[1], pos.value.xyz[2]
                                    ),
                                );
                            }
                            match camp_return.observe(s.capture_start, drift, now) {
                                Step::Move => {}
                                Step::Wait => {
                                    idle_camp_capture = Some(s.capture_start);
                                    return Ok(());
                                }
                                Step::Receding => {
                                    publish(
                                        &shared,
                                        State::Armed,
                                        if is_patrol {
                                            "Patrol paused while distance increases"
                                        } else {
                                            "Camp paused while distance increases"
                                        },
                                    );
                                    return Ok(());
                                }
                                Step::Stalled => {
                                    publish(
                                        &shared,
                                        State::Armed,
                                        if is_patrol {
                                            "Patrol blocked; retrying after a fresh position"
                                        } else {
                                            "Camp blocked; retrying after a fresh position"
                                        },
                                    );
                                    return Ok(());
                                }
                                Step::Hold => {
                                    if is_patrol {
                                        let bias_deg =
                                            f64::from(camp_return.heading.bias) * 360.0 / 65536.0;
                                        camp_return = CampReturn::default();
                                        let paused =
                                            patrol_watchdog.record_redirect(now, pos.value.xyz);
                                        if paused {
                                            let stalls = patrol_watchdog.consecutive_stalls();
                                            crate::combat_log::record(
                                                "patrol",
                                                format!(
                                                    "stuck repeatedly toward {label} ({drift:.0}u, pos=({:.0},{:.0},{:.0}), bias={bias_deg:.1}deg, stalls={stalls}); pausing for {}s or until moved",
                                                    pos.value.xyz[0],
                                                    pos.value.xyz[1],
                                                    pos.value.xyz[2],
                                                    PATROL_STUCK_PAUSE.as_secs()
                                                ),
                                            );
                                            publish(
                                                &shared,
                                                State::Armed,
                                                format!(
                                                    "Patrol paused: stuck after {stalls} stalls; waiting {}s or to move",
                                                    PATROL_STUCK_PAUSE.as_secs()
                                                ),
                                            );
                                        } else {
                                            let next_index = 1 - patrol_index;
                                            let next_label = PatrolRoute::label(next_index);
                                            patrol_index = next_index;
                                            if let Ok(mut m) = shared.mailbox.lock() {
                                                m.patrol_target = next_index;
                                            }
                                            crate::combat_log::record(
                                                "patrol",
                                                format!(
                                                    "stuck toward {label} ({drift:.0}u, pos=({:.0},{:.0},{:.0}), bias={bias_deg:.1}deg); forcing return to {next_label}",
                                                    pos.value.xyz[0], pos.value.xyz[1], pos.value.xyz[2]
                                                ),
                                            );
                                            publish(
                                                &shared,
                                                State::Armed,
                                                format!(
                                                    "Patrol stuck toward {label}; forcing return to {next_label}"
                                                ),
                                            );
                                        }
                                    } else {
                                        publish(
                                            &shared,
                                            State::Armed,
                                            "Camp paused until closer to anchor or reset",
                                        );
                                    }
                                    return Ok(());
                                }
                            }
                            if !budget.movement_ready(now) { return Ok(()); }
                            let temporary;
                            let l = if u.mode == InputMode::Camp {
                                let Ok(reservation) = reserve(Owner::Combat) else { return Ok(()); };
                                temporary = reservation;
                                &temporary
                            } else {
                                lease.as_ref().ok_or("Input lease missing")?
                            };
                            let move_deadline = s.expires_at.min(s.capture_start + Duration::from_millis(u.config.freshness_ms));
                            let auth_epoch = shared.authorization_epoch.load(Ordering::Acquire);
                            let move_epoch = shared.move_authorization_epoch.load(Ordering::Acquire);
                            // Let a newer capture win before submission. Once submitted,
                            // drain the acknowledgement under the original deadline.
                            if shared.mailbox.lock().map_err(|_| "Input mailbox fault")?.latest.is_some() {
                                return Ok(());
                            }
                            let client = native.as_mut().ok_or("Native movement bridge unavailable")?;
                            dispatch_started = true;
                            camp_return.submitted();
                            let cancel_camp = camp_anchor.clone();
                            let cancel_patrol = active_patrol.clone();
                            let step_goal = if is_patrol {
                                PatrolRoute::step_target(pos.value.xyz, anchor.xyz)
                            } else {
                                anchor.xyz.map(|v| v as f32)
                            };
                            // Client::move_step invokes `is_cancelled` once before sending and
                            // then repeatedly while draining the acknowledgement. Enforce the
                            // strict `authorization_epoch` before sending; relax to
                            // `move_authorization_epoch` only once the frame is in flight.
                            let mut move_pre_send = true;
                            let mut is_cancelled = || {
                                let pre_send = std::mem::take(&mut move_pre_send);
                                if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                    emergency_stop();
                                    shared.stop.store(true, Ordering::Release);
                                }
                                let still_active = shared.mailbox.lock().is_ok_and(|m| {
                                    if let Some(ref route) = cancel_patrol {
                                        m.patrol.as_ref().is_some_and(|p| Arc::ptr_eq(p, route))
                                    } else if let Some(ref camp) = cancel_camp {
                                        m.camp.as_ref().is_some_and(|a| Arc::ptr_eq(a, camp))
                                    } else {
                                        false
                                    }
                                });
                                let epoch_reason = if pre_send {
                                    (shared.authorization_epoch.load(Ordering::Acquire)
                                        != auth_epoch)
                                        .then_some("authorization_epoch")
                                } else {
                                    (shared.move_authorization_epoch.load(Ordering::Acquire)
                                        != move_epoch)
                                        .then_some("move_authorization_epoch")
                                };
                                if shared.stop.load(Ordering::Acquire) {
                                    Some("stop_flag")
                                } else if l.cancelled() {
                                    Some("lease_cancelled")
                                } else if shared.arm_epoch.load(Ordering::Acquire)
                                    != active_arm_epoch
                                {
                                    Some("arm_epoch")
                                } else if arm_generation != cancellation_generation() {
                                    Some("arm_generation")
                                } else if let Some(reason) = epoch_reason {
                                    Some(reason)
                                } else if !still_active {
                                    Some("route_changed")
                                } else if backend
                                    .validate(&s.binding, shared.experimental)
                                    .is_err()
                                {
                                    Some("validate_err")
                                } else {
                                    None
                                }
                            };
                            let outcome = client.move_step(
                                &s.binding,
                                step_goal,
                                CampAnchor::ARRIVAL_RADIUS as f32,
                                camp_return.heading.bias,
                                move_deadline,
                                &mut is_cancelled,
                            )?;
                            match outcome {
                                crate::native_bridge::MoveActionResult::FlightModeActive(reason) => {
                                    dispatch_started = false;
                                    let now = Instant::now();
                                    camp_return.pause_stall(now);
                                    patrol_watchdog.pause();
                                    let player_z = pos.value.xyz[2];
                                    let attempt = match exit_flight_guard.decide(now) {
                                        ExitFlightDecision::Wait => {
                                            publish(
                                                &shared,
                                                State::Armed,
                                                format!(
                                                    "{} waiting to exit flight mode (z={player_z:.0}): {reason}",
                                                    if is_patrol { "Patrol" } else { "Camp return" }
                                                ),
                                            );
                                            return Ok(());
                                        }
                                        ExitFlightDecision::Exhausted { attempts, first } => {
                                            if first {
                                                crate::combat_log::record(
                                                    if is_patrol { "patrol" } else { "camp" },
                                                    format!(
                                                        "flight mode remained active after {attempts} exit toggles (z={player_z:.0}); stopping further toggles (exit flight manually to resume)"
                                                    ),
                                                );
                                            }
                                            publish(
                                                &shared,
                                                State::Armed,
                                                format!(
                                                    "{} paused: flight mode active after {attempts} exit toggles (z={player_z:.0}); exit flight manually to resume",
                                                    if is_patrol { "Patrol" } else { "Camp return" }
                                                ),
                                            );
                                            return Ok(());
                                        }
                                        ExitFlightDecision::Send(attempt) => attempt,
                                    };
                                    crate::combat_log::record(
                                        if is_patrol { "patrol" } else { "camp" },
                                        format!(
                                            "flight mode detected (z={player_z:.0}); exiting via native Supermove toggle (attempt {attempt}/{})",
                                            camp_return::MAX_EXIT_FLIGHT_ATTEMPTS
                                        ),
                                    );
                                    publish(
                                        &shared,
                                        State::Executing,
                                        "Exiting flight mode before moving",
                                    );
                                    exit_flight_guard.record_attempt(now);
                                    dispatch_started = true;
                                    let mut exit_cancelled = || {
                                        is_cancelled().or_else(|| {
                                            (shared.authorization_epoch.load(Ordering::Acquire)
                                                != auth_epoch)
                                                .then_some("authorization_epoch")
                                        })
                                    };
                                    let exit_outcome = client.exit_flight(
                                        &s.binding,
                                        move_deadline,
                                        &mut exit_cancelled,
                                    )?;
                                    exit_flight_guard.refresh_settle(Instant::now());
                                    let exit_guard = native_action_result(
                                        exit_outcome,
                                        &mut dispatch_started,
                                        &mut budget,
                                        "exit flight",
                                    );
                                    let warning = note_action_conflict(
                                        &mut physical_conflict,
                                        "exit flight",
                                        exit_guard.as_deref(),
                                    );
                                    budget.movement_finished(Instant::now(), exit_guard.is_some());
                                    if let Some(why) = exit_guard {
                                        exit_flight_guard.rollback_guarded();
                                        if client.needs_reconnect() {
                                            return Err(format!(
                                                "Native movement bridge needs reconnect: {why}"
                                            ));
                                        }
                                        publish(
                                            &shared,
                                            State::Armed,
                                            warning.unwrap_or_else(|| {
                                                format!(
                                                    "{} paused in flight mode: {why}",
                                                    if is_patrol { "Patrol" } else { "Camp return" }
                                                )
                                            }),
                                        );
                                    } else {
                                        crate::combat_log::record(
                                            if is_patrol { "patrol" } else { "camp" },
                                            "exited flight mode; waiting for fresh grounded observation",
                                        );
                                        publish(
                                            &shared,
                                            State::Armed,
                                            "Exited flight mode; resuming movement",
                                        );
                                    }
                                }
                                crate::native_bridge::MoveActionResult::Moved => {
                                    exit_flight_guard.reset();
                                    let _ = native_action_result(
                                        crate::native_bridge::NativeActionResult::Completed,
                                        &mut dispatch_started,
                                        &mut budget,
                                        "movement",
                                    );
                                    note_action_conflict(&mut physical_conflict, "movement", None);
                                    budget.movement_finished(Instant::now(), false);
                                    camp_return.heading.acknowledge(Instant::now(), offset);
                                    let message = if is_patrol {
                                        format!("Patrolling to {label} ({drift:.0}u)")
                                    } else {
                                        format!("Returning to camp ({drift:.0}u)")
                                    };
                                    publish(&shared, State::Executing, message);
                                }
                                crate::native_bridge::MoveActionResult::Guarded(reason) => {
                                    let guard = native_action_result(
                                        crate::native_bridge::NativeActionResult::Guarded(reason),
                                        &mut dispatch_started,
                                        &mut budget,
                                        "movement",
                                    )
                                    .unwrap_or_default();
                                    let warning = note_action_conflict(
                                        &mut physical_conflict,
                                        "movement",
                                        Some(&guard),
                                    );
                                    let now = Instant::now();
                                    camp_return.pause_stall(now);
                                    patrol_watchdog.pause();
                                    budget.movement_finished(now, true);
                                    if client.needs_reconnect() {
                                        return Err(format!(
                                            "Native movement bridge needs reconnect: {guard}"
                                        ));
                                    }
                                    publish(
                                        &shared,
                                        State::Armed,
                                        warning.unwrap_or_else(|| {
                                            format!(
                                                "{} paused: {guard}",
                                                if is_patrol { "Patrol" } else { "Camp return" }
                                            )
                                        }),
                                    );
                                }
                            }
                        }
                        Ok(())
                    };
                    // Camp returns before combat; Patrol yields to Auto Combat when
                    // a hostile target is in range and an ability is ready.
                    if combat_run && has_move {
                        return run_move();
                    }
                    if u.mode != InputMode::Combat || !command_ready {
                        return if patrol_can_move { run_move() } else { Ok(()) };
                    }
                    let l = lease.as_ref().ok_or("Input lease missing")?;
                    if preflight_after.is_some_and(|until| Instant::now() < until)
                        || preflight_sequence.is_some_and(|seq| s.sequence <= seq)
                    {
                        return if patrol_can_move { run_move() } else { Ok(()) };
                    }
                    preflight_after = None;
                    preflight_sequence = None;
                    if u.config.auto_target && s.player.current_target.is_none() {
                        let now = Instant::now();
                        timed_out_targets.retain(|_, until| *until > now);
                        if observed(&s.player.target_state, &u.config, s, now) != Some(&None) {
                            if patrol_can_move {
                                return run_move();
                            }
                            publish(&shared, State::Armed, "Waiting for an observed empty target slot; automatic selection inhibited");
                            return Ok(());
                        }
                        let epoch = shared.authorization_epoch.load(Ordering::Acquire);
                        if let Some(candidate) = crate::combat_targeting::candidate_excluding(
                            &u.config,
                            s,
                            now,
                            &timed_out_targets,
                        )? {
                            let mailbox =
                                shared.mailbox.lock().map_err(|_| "Input mailbox fault")?;
                            if mailbox.stop || mailbox.pause || mailbox.shutdown {
                                return Err("Target selection stopped before dispatch".into());
                            }
                            if let Some(latest) = &mailbox.latest {
                                let snapshot = latest
                                    .snapshot
                                    .as_ref()
                                    .ok_or("Selection observation unavailable")?;
                                let next = crate::combat_targeting::candidate_excluding(
                                    &latest.config,
                                    snapshot,
                                    Instant::now(),
                                    &timed_out_targets,
                                )?
                                .ok_or("Target selection superseded")?;
                                if latest.config != u.config
                                    || next.binding != candidate.binding
                                    || next.target != candidate.target
                                    || next.action != candidate.action
                                    || next.rule_id != candidate.rule_id
                                    || next.sequence < candidate.sequence
                                {
                                    return Err("Target selection authorization changed".into());
                                }
                            }
                            drop(mailbox);
                            if std::env::var_os("DCUO_COMBAT_TRACE").as_deref()
                                == Some(std::ffi::OsStr::new("1"))
                            {
                                let rank = s.entities.iter().position(|entity|
                                    Some(entity.key) == candidate.target);
                                eprintln!("combat target plan: capture_candidate_rank={rank:?}; fresh native relationship required");
                            }
                            crate::combat_log::record(
                                "target",
                                format!(
                                    "select {:?} {}",
                                    candidate.action.kind,
                                    describe_target(s, candidate.target)
                                ),
                            );
                            publish(
                                &shared,
                                State::Executing,
                                "Selecting one native hostile target; awaiting fresh confirmation",
                            );
                            let client = native.as_mut().ok_or("Native target bridge unavailable")?;
                            budget.charge(Instant::now());
                            dispatch_started = true;
                            let outcome = client
                                .select_target(&u.config, &candidate, || {
                                    if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                        emergency_stop();
                                        shared.stop.store(true, Ordering::Release);
                                    }
                                    if shared.stop.load(Ordering::Acquire) {
                                        Some("stop_flag")
                                    } else if l.cancelled() {
                                        Some("lease_cancelled")
                                    } else if shared.arm_epoch.load(Ordering::Acquire)
                                        != active_arm_epoch
                                    {
                                        Some("arm_epoch")
                                    } else if arm_generation != cancellation_generation() {
                                        Some("arm_generation")
                                    } else if shared.authorization_epoch.load(Ordering::Acquire)
                                        != epoch
                                    {
                                        Some("authorization_epoch")
                                    } else if backend
                                        .validate(&s.binding, shared.experimental)
                                        .is_err()
                                    {
                                        Some("validate_err")
                                    } else {
                                        None
                                    }
                                })?;
                            let guard = native_action_result(
                                outcome,
                                &mut dispatch_started,
                                &mut budget,
                                "target selection",
                            );
                            let warning = note_action_conflict(
                                &mut physical_conflict,
                                "target selection",
                                guard.as_deref(),
                            );
                            if let Some(reason) = guard {
                                preflight_after =
                                    Some(Instant::now() + Duration::from_millis(300));
                                preflight_sequence = Some(s.sequence);
                                publish(
                                    &shared,
                                    State::Armed,
                                    warning.unwrap_or_else(|| {
                                        format!("Waiting after preflight guard ({reason})")
                                    }),
                                );
                                return Ok(());
                            }
                            pending = Some(Confirmation::new(
                                s,
                                ConfirmationKind::Target(
                                    candidate.target.ok_or("Selection target missing")?,
                                ),
                                Instant::now(),
                            ));
                            return Ok(());
                        } else if patrol_can_move {
                            return run_move();
                        } else {
                            publish(
                                &shared,
                                State::Armed,
                                "Waiting for a ready ability and hostile NPC in range",
                            );
                            return Ok(());
                        }
                    }
                    let now = Instant::now();
                    timed_out_targets.retain(|_, until| *until > now);
                    let Some(intent) = (match pending_intent(u, s, &consumed, now) {
                        Ok(intent) => {
                            skipped_expired_intent = None;
                            intent
                        }
                        Err(why) if why == "intent expired or superseded" => {
                            let key = u
                                .intent
                                .as_ref()
                                .map(|i| (i.rule_id, i.sequence, i.expires_at));
                            if skipped_expired_intent != key {
                                skipped_expired_intent = key;
                                if let Some((rule_id, _, _)) = key
                                    && let Ok(mut rules) = shared.replan_rules.lock()
                                {
                                    rules.insert(rule_id);
                                }
                                crate::combat_log::record(
                                    "wait",
                                    "combat intent skipped: intent expired or superseded before dispatch",
                                );
                            }
                            None
                        }
                        Err(why) => return Err(why),
                    }) else {
                        if patrol_can_move {
                            return run_move();
                        }
                        publish(
                            &shared,
                            State::Armed,
                            "Waiting for ability readiness and target eligibility",
                        );
                        return Ok(());
                    };
                    if intent
                        .target
                        .is_some_and(|key| timed_out_targets.get(&key).is_some_and(|until| now < *until))
                    {
                        if patrol_can_move {
                            return run_move();
                        }
                        publish(
                            &shared,
                            State::Armed,
                            "Skipping timed-out target; waiting for another target",
                        );
                        return Ok(());
                    }
                    if consumed
                        .get(&intent.rule_id)
                        .is_none_or(|seq| intent.sequence > *seq)
                    {
                        let authorization_epoch =
                            shared.authorization_epoch.load(Ordering::Acquire);
                        // Read the newest mailbox again immediately before dispatch.
                        let stale_before_dispatch = if let Ok(m) = shared.mailbox.lock() {
                            if m.stop || m.pause || m.shutdown {
                                return Err("Stop requested".into());
                            }
                            if let Some(newest) = &m.latest {
                                let latest_snapshot =
                                    newest.snapshot.as_ref().ok_or("Observation unavailable")?;
                                match intent.validate(
                                    &newest.config,
                                    latest_snapshot,
                                    Instant::now(),
                                ) {
                                    Ok(()) => false,
                                    Err(why) if why == "intent expired or superseded" => true,
                                    Err(why) => return Err(why),
                                }
                            } else {
                                false
                            }
                        } else {
                            return Err("Input mailbox fault".into());
                        };
                        if stale_before_dispatch {
                            if let Ok(mut rules) = shared.replan_rules.lock() {
                                rules.insert(intent.rule_id);
                            }
                            crate::combat_log::record(
                                "wait",
                                "combat intent skipped: intent expired or superseded before dispatch",
                            );
                            publish(
                                &shared,
                                State::Armed,
                                "Waiting for a fresh combat intent before dispatch",
                            );
                            return Ok(());
                        }
                        if shared.experimental
                            && !matches!(intent.action.kind, ActionKind::Ability(2 | 3))
                        {
                            return Err("Native combat currently supports ability slots 2/3".into());
                        }
                        consumed.insert(intent.rule_id, intent.sequence); // Failed/unknown delivery is consumed too; never retry.
                        crate::combat_log::record(
                            "cast",
                            format!(
                                "dispatch {:?} rule={} {}",
                                intent.action.kind,
                                intent.rule_id,
                                describe_target(s, intent.target)
                            ),
                        );
                        publish(
                            &shared,
                            State::Executing,
                            format!(
                                "Requesting original native {:?} events; cast outcome unknown",
                                intent.action.kind
                            ),
                        );
                        let client = native.as_mut().ok_or("Native ability bridge unavailable")?;
                        budget.charge(Instant::now());
                        dispatch_started = true;
                        let outcome = client
                            .cast(&u.config, intent, || {
                                if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                    emergency_stop();
                                    shared.stop.store(true, Ordering::Release);
                                }
                                if shared.stop.load(Ordering::Acquire) {
                                    Some("stop_flag")
                                } else if l.cancelled() {
                                    Some("lease_cancelled")
                                } else if shared.arm_epoch.load(Ordering::Acquire)
                                    != active_arm_epoch
                                {
                                    Some("arm_epoch")
                                } else if arm_generation != cancellation_generation() {
                                    Some("arm_generation")
                                } else if shared.authorization_epoch.load(Ordering::Acquire)
                                    != authorization_epoch
                                {
                                    Some("authorization_epoch")
                                } else if backend
                                    .validate(&s.binding, shared.experimental)
                                    .is_err()
                                {
                                    Some("validate_err")
                                } else {
                                    None
                                }
                            })?;
                        let guard = native_action_result(
                            outcome,
                            &mut dispatch_started,
                            &mut budget,
                            "cast",
                        );
                        let warning = note_action_conflict(
                            &mut physical_conflict,
                            "cast",
                            guard.as_deref(),
                        );
                        if let Some(reason) = guard {
                            preflight_after = Some(Instant::now() + Duration::from_millis(300));
                            preflight_sequence = Some(s.sequence);
                            publish(
                                &shared,
                                State::Armed,
                                warning.unwrap_or_else(|| {
                                    format!("Waiting after preflight guard ({reason})")
                                }),
                            );
                            return Ok(());
                        }
                        let ActionKind::Ability(slot) = intent.action.kind else {
                            return Err("Only ability cooldown confirmation is supported".into());
                        };
                        patrol_hold_guard.record_progress(Instant::now());
                        pending = Some(Confirmation::new_cooldown(
                            s,
                            slot,
                            intent.target,
                            Instant::now(),
                        ));
                        publish(
                            &shared,
                            State::Executing,
                            format!("Native release confirmed; waiting for slot {slot} cooldown"),
                        );
                    }
                    Ok(())
                });
            if let Err(e) = valid {
                let now = Instant::now();
                if let Some(confirmation) = &pending
                    && confirmation.requires_hold()
                    && now >= confirmation.deadline
                    && let Some(key) = confirmation.target
                {
                    timed_out_targets.insert(key, now + TARGET_TIMEOUT_BLACKLIST);
                    let elapsed_ms = now.saturating_duration_since(confirmation.sent).as_millis();
                    let slot_label = match confirmation.kind {
                        ConfirmationKind::Cooldown(slot) => format!("slot {slot} "),
                        ConfirmationKind::Target(_) => String::new(),
                    };
                    let target_desc = current
                        .as_ref()
                        .and_then(|u| u.snapshot.as_ref())
                        .map(|s| describe_target(s, Some(key)))
                        .unwrap_or_else(|| format!("target=#{}", key.object_index));
                    crate::combat_log::record(
                        "target",
                        format!(
                            "blacklist #{} for {}s after {slot_label}cooldown timeout ({elapsed_ms}ms, {target_desc})",
                            key.object_index,
                            TARGET_TIMEOUT_BLACKLIST.as_secs()
                        ),
                    );
                }
                if shared.experimental {
                    preserve_retired_host(
                        &mut retired_host,
                        native.as_ref().map(|client| client.recovery_identity()),
                        confirmation_pending
                            || dispatch_started
                            || native
                                .as_ref()
                                .is_some_and(|client| client.needs_reconnect())
                            || pending.as_ref().is_some_and(Confirmation::requires_hold),
                    );
                    if let Some(retired) = retired_host {
                        let camp_only = retired.restricted
                            && current.as_ref().is_some_and(|u| u.mode == InputMode::Camp);
                        let delay = if camp_only {
                            CAMP_RETRY
                        } else {
                            Duration::from_secs(1)
                        };
                        // Never shorten an outstanding proof retry deadline.
                        recovery_after =
                            Some(recovery_after.map_or(now + delay, |at| at.max(now + delay)));
                    }
                }
                pending_arm = None;
                pending = None;
                preflight_after = None;
                preflight_sequence = None;
                deliberate_request = false;
                armed = false;
                lease = None;
                native = None;
                publish(
                    &shared,
                    if retired_host.is_some() {
                        State::CoolingDown
                    } else {
                        guard_failure(confirmation_pending, dispatch_started)
                    },
                    e,
                );
            }
        }
        let Ok(m) = shared.mailbox.lock() else {
            break;
        };
        // A retained recovery ticket alone cannot rearm a stopped worker.
        let wait_ms = if armed || pending_arm.is_some() || pending.is_some() {
            10
        } else {
            100
        };
        let _ = shared.wake.wait_timeout(m, Duration::from_millis(wait_ms));
    }
    drop(lease);
}
fn wait_shutdown(shared: &Shared) {
    loop {
        let Ok(mut m) = shared.mailbox.lock() else {
            return;
        };
        if m.shutdown {
            return;
        }
        if m.stop {
            m.stop = false;
            m.status = Status {
                state: State::Stopped,
                reason: "Stopped; desktop backend unavailable".into(),
            };
        }
        let _ = shared.wake.wait_timeout(m, Duration::from_millis(100));
    }
}

#[cfg(test)]
pub(crate) static LEASE_TEST: Mutex<()> = Mutex::new(());

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn retired_ticket_survives_clean_drops_and_unknown_recovery_hosts() {
        let old = wire::HostIdentity {
            process_id: 42,
            created: 100,
        };
        let replacement = wire::HostIdentity {
            process_id: 43,
            created: 200,
        };
        let mut ticket = None;
        preserve_retired_host(&mut ticket, Some((old, false)), false);
        assert_eq!(ticket, None);
        preserve_retired_host(&mut ticket, Some((old, false)), true);
        preserve_retired_host(&mut ticket, None, false);
        preserve_retired_host(&mut ticket, Some((replacement, true)), true);
        let retired = ticket.unwrap();
        assert_eq!(retired.identity, old);
        let mut config = Config::ability_test();
        config.rules.clear();
        for mode in [InputMode::Camp, InputMode::Activity] {
            assert_eq!(
                retired.scope(mode, &config).unwrap(),
                wire::RecoveryScope::Combat(vec![wire::Slot::Two, wire::Slot::Three])
            );
            let mut ticket = None;
            preserve_retired_host(&mut ticket, Some((replacement, true)), true);
            let restricted = ticket.unwrap();
            assert_eq!(
                restricted.scope(mode, &config).unwrap(),
                wire::RecoveryScope::Noncombat
            );
            assert!(restricted.scope(InputMode::Combat, &config).is_err());
        }
    }
    #[test]
    fn recovery_backoff_includes_the_full_second() {
        let now = Instant::now();
        let next = Some(now + Duration::from_secs(1));
        assert!(recovery_waiting(next, now + Duration::from_millis(999)));
        assert!(!recovery_waiting(next, now + Duration::from_secs(1)));
        assert!(!recovery_waiting(None, now));
    }
    #[test]
    fn recovery_slots_deduplicates_enabled_abilities_and_rejects_other_actions() {
        let mut config = Config::ability_test();
        let mut rule = config.rules[0].clone();
        rule.enabled = true;
        rule.action.kind = ActionKind::Ability(2);
        config.rules = vec![rule.clone(), rule.clone()];
        rule.action.kind = ActionKind::Ability(3);
        config.rules.push(rule.clone());
        assert_eq!(
            recovery_slots(&config).unwrap(),
            vec![wire::Slot::Two, wire::Slot::Three]
        );
        rule.action.kind = ActionKind::Attack;
        rule.enabled = false;
        config.rules.push(rule.clone());
        assert!(recovery_slots(&config).is_ok());
        config.rules.last_mut().unwrap().enabled = true;
        assert!(recovery_slots(&config).is_err());
        config.rules.clear();
        assert!(recovery_slots(&config).is_err());
    }
    fn arm_fixture(now: Instant) -> Update {
        use crate::combat::{ActionEvidence, Coverage, Field, Player, Predicate, Rule, Trigger};
        let f = |value| {
            Some(Field {
                value,
                observed_at: now,
            })
        };
        let action = Action {
            kind: ActionKind::Ability(1),
            primitive: Primitive::Tap,
            keys: vec!["1".into()],
            duration_ms: 0,
            contract_revision: 1,
            targeted: false,
        };
        let rule = Rule {
            id: 1,
            name: "cue".into(),
            enabled: true,
            priority: 0,
            predicate: Predicate::Cue,
            action: action.clone(),
            trigger: Trigger::OncePerEntry,
            enter_range: 5.,
            exit_range: 6.,
            hard_range: 5.5,
            uncertainty: 0.,
            dwell_ms: 0,
            minimum_interval_ms: 100,
        };
        Update {
            mode: InputMode::Combat,
            config: Config {
                enabled: true,
                rules: vec![rule],
                ..Config::default()
            },
            intent: None,
            snapshot: Some(Snapshot {
                binding: Binding {
                    pawn: 0x10000,
                    context_generation: 0,
                    pid: 1,
                    process_start: 1,
                    build: crate::native::PROFILE_ID.into(),
                    profile: crate::native::COMBAT_ACTION_PROFILE.into(),
                    session: 1,
                    world: 1,
                    owner: 1,
                },
                sequence: 1,
                capture_start: now,
                capture_end: now,
                expires_at: now + Duration::from_millis(300),
                entities: vec![],
                coverage: Coverage::Unavailable,
                player: Player {
                    owner: Some(Field {
                        value: 1,
                        observed_at: now,
                    }),
                    alive: f(true),
                    gameplay: f(true),
                    actions: vec![ActionEvidence {
                        action: Some(action),
                        target: None,
                        kind: ActionKind::Ability(1),
                        contract_revision: 1,
                        ready: f(false),
                        eligible: f(true),
                        range: f(false),
                        targetless: f(true),
                        cue: f(false),
                    }],
                    ..Player::default()
                },
            }),
        }
    }
    #[test]
    fn cooldown_confirmation_waits_for_fresh_exact_slot_and_stops_at_deadline() {
        use crate::combat::{AbilityStatus, Field};
        let now = Instant::now();
        let update = arm_fixture(now);
        let old = update.snapshot.as_ref().unwrap();
        let pending = Confirmation::new(old, ConfirmationKind::Cooldown(2), now);
        let mut snapshot = old.clone();
        let fresh = now + Duration::from_millis(1);
        snapshot.player.abilities = vec![AbilityStatus {
            slot: 2,
            name: "Birds' Blitz".into(),
            cooldown_ms: Some(Field {
                value: 1000,
                observed_at: fresh,
            }),
            resources_ready: None,
            range_units: None,
        }];
        assert_eq!(
            pending.check(&update.config, &snapshot, fresh).unwrap(),
            ConfirmationProgress::Waiting
        );
        snapshot.sequence += 1;
        snapshot.capture_start = fresh;
        snapshot.capture_end = fresh;
        assert_eq!(
            pending.check(&update.config, &snapshot, fresh).unwrap(),
            ConfirmationProgress::Confirmed
        );
        snapshot.player.abilities[0]
            .cooldown_ms
            .as_mut()
            .unwrap()
            .value = 0;
        assert_eq!(
            pending.check(&update.config, &snapshot, fresh).unwrap(),
            ConfirmationProgress::Waiting
        );
        assert!(
            pending
                .check(&update.config, &snapshot, now + Duration::from_secs(2))
                .is_err()
        );
        snapshot.player.abilities[0].cooldown_ms = None;
        assert_eq!(
            pending.check(&update.config, &snapshot, fresh).unwrap(),
            ConfirmationProgress::Waiting
        );
        assert!(
            pending
                .check(&update.config, &snapshot, now + Duration::from_secs(2))
                .is_err()
        );
        snapshot.player.abilities[0].slot = 3;
        assert_eq!(
            pending.check(&update.config, &snapshot, fresh).unwrap(),
            ConfirmationProgress::Waiting
        );
        snapshot.player.abilities[0].slot = 2;
        snapshot
            .player
            .abilities
            .push(snapshot.player.abilities[0].clone());
        assert!(pending.check(&update.config, &snapshot, fresh).is_err());
    }
    #[test]
    fn acknowledged_target_timeout_replans_only_from_newer_known_empty_state() {
        use crate::combat::{EntityKey, Field};
        let now = Instant::now();
        let update = arm_fixture(now);
        let old = update.snapshot.as_ref().unwrap();
        let expected = EntityKey {
            object_index: 1,
            object_id: 2,
            lifetime: 3,
        };
        let pending = Confirmation::new(old, ConfirmationKind::Target(expected), now);
        let late = now + Duration::from_secs(3);
        assert!(!pending.requires_hold());
        assert!(pending.check_deadline(late).is_ok());
        let mut snapshot = old.clone();
        snapshot.player.current_target = None;
        // Old captures and unknown target state never authorize recovery or another call.
        assert_eq!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Waiting
        );
        snapshot.sequence += 1;
        snapshot.capture_start = late;
        snapshot.capture_end = late;
        assert_eq!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Waiting
        );
        snapshot.player.target_state = Some(Field {
            value: None,
            observed_at: now,
        });
        assert_eq!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Waiting
        );
        snapshot.player.target_state.as_mut().unwrap().observed_at = late;
        assert!(matches!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Replan(_)
        ));
        assert_eq!(
            guard_failure(pending.requires_hold(), false),
            State::CoolingDown
        );
        // A fresh-enough field in a capture begun before the original deadline
        // cannot establish the post-timeout empty state.
        snapshot.capture_start = now + Duration::from_millis(1900);
        snapshot.capture_end = pending.deadline;
        snapshot.player.target_state.as_mut().unwrap().observed_at = pending.deadline;
        assert_eq!(
            pending
                .check(&update.config, &snapshot, pending.deadline)
                .unwrap(),
            ConfirmationProgress::Waiting
        );
    }
    #[test]
    fn target_confirmation_accepts_late_exact_target_and_preserves_changed_target() {
        use crate::combat::{EntityKey, Field};
        let now = Instant::now();
        let update = arm_fixture(now);
        let old = update.snapshot.as_ref().unwrap();
        let expected = EntityKey {
            object_index: 1,
            object_id: 2,
            lifetime: 3,
        };
        let pending = Confirmation::new(old, ConfirmationKind::Target(expected), now);
        let late = now + Duration::from_secs(3);
        let mut snapshot = old.clone();
        snapshot.sequence += 1;
        snapshot.capture_start = late;
        snapshot.capture_end = late;
        snapshot.player.current_target = Some(Field {
            value: expected,
            observed_at: late,
        });
        snapshot.player.target_state = Some(Field {
            value: Some(expected),
            observed_at: late,
        });
        assert_eq!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Confirmed
        );
        let changed = EntityKey {
            lifetime: 4,
            ..expected
        };
        snapshot.player.current_target.as_mut().unwrap().value = changed;
        // Inconsistent/partial captures remain unknown, never a successful confirmation.
        assert_eq!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Waiting
        );
        snapshot.player.target_state.as_mut().unwrap().value = Some(changed);
        assert!(matches!(
            pending.check(&update.config, &snapshot, late).unwrap(),
            ConfirmationProgress::Replan(_)
        ));
        snapshot.binding.owner += 1;
        assert!(pending.check(&update.config, &snapshot, late).is_err());
        assert_eq!(
            guard_failure(pending.requires_hold(), false),
            State::CoolingDown
        );
    }
    #[test]
    fn target_recovery_never_weakens_unknown_delivery_or_ability_confirmation_holds() {
        let now = Instant::now();
        let update = arm_fixture(now);
        let old = update.snapshot.as_ref().unwrap();
        let target = Confirmation::new(
            old,
            ConfirmationKind::Target(crate::combat::EntityKey {
                object_index: 1,
                object_id: 2,
                lifetime: 3,
            }),
            now,
        );
        let cast = Confirmation::new(old, ConfirmationKind::Cooldown(2), now);
        assert_eq!(
            guard_failure(target.requires_hold(), false),
            State::CoolingDown
        );
        assert_eq!(guard_failure(cast.requires_hold(), false), State::Blocked);
        // Any uncertain transport after starting dispatch still latches even
        // though no Completed target acknowledgement created a watch.
        assert_eq!(guard_failure(false, true), State::Blocked);
        assert!(cast.check_deadline(now + Duration::from_secs(3)).is_err());
    }
    #[test]
    fn camp_capture_and_return_require_valid_positions_and_use_distinct_thresholds() {
        use crate::combat::{Field, Position};
        let now = Instant::now();
        let mut snapshot = arm_fixture(now).snapshot.unwrap();
        let config = Config::default();
        let pos = |x, z| Position {
            world: 1,
            frame: 1,
            xyz: [x, 0., z],
        };
        snapshot.player.position = Some(Field {
            value: pos(0., 0.),
            observed_at: now,
        });
        let anchor = CampAnchor::capture(&config, &snapshot, now).unwrap();
        assert!(CampAnchor::capture(&config, &snapshot, snapshot.expires_at).is_none());
        snapshot.player.position.as_mut().unwrap().value.world = 2;
        assert!(CampAnchor::capture(&config, &snapshot, now).is_none());
        snapshot.player.position.as_mut().unwrap().value = pos(f64::NAN, 0.);
        assert!(CampAnchor::capture(&config, &snapshot, now).is_none());
        assert_eq!(anchor.decision(&pos(100., 0.), false), CampDecision::Wait);
        assert_eq!(
            anchor.decision(&pos(101., 0.), false),
            CampDecision::Move(101.)
        );
        assert_eq!(
            anchor.decision(&pos(50., 0.), true),
            CampDecision::Move(50.)
        );
        assert_eq!(
            anchor.decision(&pos(35., 0.), true),
            CampDecision::Arrived(35.)
        );
        assert_eq!(anchor.decision(&pos(40., 0.), false), CampDecision::Wait);
        assert_eq!(anchor.decision(&pos(2501., 0.), true), CampDecision::Clear);
        assert_eq!(
            anchor.decision(&pos(120., 401.), false),
            CampDecision::Clear
        );
        assert_eq!(
            anchor.decision(&pos(f64::NAN, 0.), true),
            CampDecision::Wait
        );
    }

    #[test]
    fn camp_without_combat_routes_only_to_restricted_movement_and_activity() {
        let runtime = Runtime::experimental_without_worker();
        let now = Instant::now();
        let mut snapshot = arm_fixture(now).snapshot.unwrap();
        snapshot.player.position = Some(crate::combat::Field {
            value: crate::combat::Position {
                world: 1,
                frame: 1,
                xyz: [1., 2., 3.],
            },
            observed_at: now,
        });
        let config = Config::ability_test();
        let anchor = CampAnchor::capture(&config, &snapshot, now).unwrap();
        for (camp, expected) in [
            (None, InputMode::Activity),
            (Some(anchor), InputMode::Camp),
            (None, InputMode::Activity),
        ] {
            runtime.set_camp(camp);
            assert!(runtime.activity_update(config.clone(), Some(snapshot.clone()), None));
            let update = runtime
                .shared
                .mailbox
                .lock()
                .unwrap()
                .latest
                .take()
                .unwrap();
            assert_eq!(update.mode, expected);
            assert!(
                update.config.rules.is_empty()
                    && !update.config.auto_target
                    && update.intent.is_none()
            );
            assert!(context_valid(&update, now).is_ok());
        }
    }

    #[test]
    fn patrol_route_validates_bounds_selects_farther_point_and_excludes_camp() {
        let runtime = Runtime::experimental_without_worker();
        let now = Instant::now();
        let config = Config::ability_test();
        let snap_at = |x: f64, y: f64, z: f64, world: u64| {
            let mut s = arm_fixture(now).snapshot.unwrap();
            s.binding.world = world;
            s.player.position = Some(crate::combat::Field {
                value: crate::combat::Position {
                    world,
                    frame: 1,
                    xyz: [x, y, z],
                },
                observed_at: now,
            });
            s
        };
        let sa = snap_at(0., 0., 0., 1);
        let sb = snap_at(300., 0., 0., 1);
        let a = CampAnchor::capture(&config, &sa, now).unwrap();
        let b = CampAnchor::capture(&config, &sb, now).unwrap();
        let far_h = CampAnchor::capture(&config, &snap_at(50_000., 0., 0., 1), now).unwrap();
        let far_z = CampAnchor::capture(&config, &snap_at(100., 0., 5_000., 1), now).unwrap();
        let other_world = CampAnchor::capture(&config, &snap_at(100., 0., 0., 2), now).unwrap();
        assert!(PatrolRoute::new([a.clone(), far_h.clone()], None).is_some());
        assert!(PatrolRoute::new([a.clone(), far_z], None).is_some());
        assert!(PatrolRoute::new([a.clone(), other_world], None).is_none());
        let step = PatrolRoute::step_target([0., 0., 0.], [20_463., 0., 600.]);
        assert!((step[0] - 2_000.).abs() < 1e-3 && step[1].abs() < 1e-3);
        assert!((step[2] - 350.).abs() < 1e-3);
        assert_eq!(
            far_h.decision_with_limits(
                &crate::combat::Position {
                    world: 1,
                    frame: 1,
                    xyz: [0., 0., 0.],
                },
                true,
                f64::INFINITY,
                f64::INFINITY,
            ),
            CampDecision::Move(50_000.)
        );
        // Standing at A starts toward B; standing at B starts toward A.
        assert_eq!(
            PatrolRoute::new([a.clone(), b.clone()], Some(&a))
                .unwrap()
                .start_index,
            1
        );
        let route = PatrolRoute::new([a.clone(), b.clone()], Some(&b)).unwrap();
        assert_eq!(route.start_index, 0);
        assert!((route.distance() - 300.).abs() < 1e-6);
        assert_eq!(route.elevation_offset(0.), 0.);
        assert_eq!(route.elevation_offset(400.), 400.);
        assert!(route.elevation_offset(401.) > PatrolRoute::MAX_VERTICAL_DRIFT);
        assert!(route.elevation_offset(-401.) > PatrolRoute::MAX_VERTICAL_DRIFT);
        let sloped = PatrolRoute::new(
            [
                a.clone(),
                CampAnchor::capture(&config, &snap_at(300., 0., 1_000., 1), now).unwrap(),
            ],
            None,
        )
        .unwrap();
        assert_eq!(sloped.elevation_offset(500.), 0.);
        assert_eq!(sloped.elevation_offset(1_200.), 200.);
        assert!(!sloped.elevation_offset(f64::NAN).is_finite());

        // Camp and Patrol are mutually exclusive; Patrol reuses restricted InputMode::Camp.
        runtime.set_camp(Some(a.clone()));
        assert!(runtime.camp().is_some() && runtime.patrol().is_none());
        runtime.set_patrol(Some(route));
        assert!(runtime.camp().is_none() && runtime.patrol().is_some());
        assert_eq!(runtime.patrol_target(), 0);
        assert!(runtime.activity_update(config.clone(), Some(sb.clone()), None));
        let mode = runtime
            .shared
            .mailbox
            .lock()
            .unwrap()
            .latest
            .take()
            .unwrap()
            .mode;
        assert_eq!(mode, InputMode::Camp);
        runtime.set_camp(Some(a));
        assert!(runtime.camp().is_some() && runtime.patrol().is_none());
    }

    #[test]
    fn has_active_monster_respects_range_uncertainty_liveness_and_exclusions() {
        let now = Instant::now();
        let config = Config::ability_test(); // hard_range=1500, uncertainty=25 -> effective=1475
        let make_snap = |dist: f64, alive: bool, hostile: bool| {
            let mut s = arm_fixture(now).snapshot.unwrap();
            s.player.position = Some(crate::combat::Field {
                value: crate::combat::Position {
                    world: 1,
                    frame: 7,
                    xyz: [0., 0., 0.],
                },
                observed_at: now,
            });
            s.entities = vec![crate::combat::Entity {
                key: crate::combat::EntityKey {
                    object_index: 10,
                    object_id: 99,
                    lifetime: 1,
                },
                world: 1,
                name: None,
                npc: Some(crate::combat::Field {
                    value: true,
                    observed_at: now,
                }),
                attacking: None,
                membership: Some(crate::combat::Field {
                    value: true,
                    observed_at: now,
                }),
                classification: Some(crate::combat::Field {
                    value: crate::combat::Classification::Monster,
                    observed_at: now,
                }),
                hostile: Some(crate::combat::Field {
                    value: hostile,
                    observed_at: now,
                }),
                position: Some(crate::combat::Field {
                    value: crate::combat::Position {
                        world: 1,
                        frame: 7,
                        xyz: [dist, 0., 0.],
                    },
                    observed_at: now,
                }),
                targetable: Some(crate::combat::Field {
                    value: true,
                    observed_at: now,
                }),
                alive: Some(crate::combat::Field {
                    value: alive,
                    observed_at: now,
                }),
                health: Some(crate::combat::Field {
                    value: if alive { 100. } else { 0. },
                    observed_at: now,
                }),
            }];
            s
        };
        let empty = BTreeMap::new();
        assert!(has_active_monster(
            &config,
            &make_snap(1400., true, true),
            now,
            &empty
        ));
        assert!(!has_active_monster(
            &config,
            &make_snap(1490., true, true),
            now,
            &empty
        ));
        assert!(!has_active_monster(
            &config,
            &make_snap(500., false, true),
            now,
            &empty
        ));
        assert!(!has_active_monster(
            &config,
            &make_snap(500., true, false),
            now,
            &empty
        ));
        let snap = make_snap(500., true, true);
        let mut excluded = BTreeMap::new();
        excluded.insert(snap.entities[0].key, now + Duration::from_secs(5));
        assert!(!has_active_monster(&config, &snap, now, &excluded));
    }

    #[test]
    fn activity_mailbox_strips_combat_permissions_and_obeys_gameplay_and_cancellation() {
        let _serial = LEASE_TEST.lock().unwrap();
        let runtime = Runtime::experimental_without_worker();
        let now = Instant::now();
        let snapshot = arm_fixture(now).snapshot;
        let config = Config::ability_test();
        let generation = cancellation_generation();
        let arm = Some((now + Duration::from_secs(1), generation));
        assert!(runtime.activity_update(config.clone(), snapshot.clone(), arm));
        let mut update = runtime
            .shared
            .mailbox
            .lock()
            .unwrap()
            .latest
            .take()
            .unwrap();
        assert!(update.mode == InputMode::Activity && !update.config.auto_target);
        assert!(update.config.rules.is_empty() && update.intent.is_none());
        assert!(context_valid(&update, now).is_ok());
        assert!(arm_eligible(&update, now).is_err());
        update.snapshot.as_mut().unwrap().player.gameplay = None;
        assert!(context_valid(&update, now).is_err());
        runtime.stop();
        assert!(!runtime.activity_update(config.clone(), snapshot.clone(), arm));
        runtime.test_complete_cancellation();
        emergency_stop();
        assert!(!runtime.activity_update(config, snapshot, arm));
        assert!(!runtime.test_has_arm_request());
    }

    #[test]
    fn guard_log_tag_separates_post_cast_gameplay_lock() {
        assert_eq!(
            guard_log_tag("Native movement gameplay locked: pawn flags 0x4000000"),
            "wait"
        );
        assert_eq!(
            guard_log_tag("Native activity gameplay locked: pawn flags 0x4000000"),
            "wait"
        );
        assert_eq!(
            guard_log_tag("Physical key conflicts with camp return (held: LWin)"),
            "guard"
        );
        assert_eq!(
            guard_log_tag("Native movement gameplay locked: pawn flags 0x4000"),
            "guard"
        );
        assert_eq!(
            guard_log_tag("Native movement gameplay locked: pawn flags 0x40000000"),
            "guard"
        );
    }

    #[test]
    fn physical_guard_inhibits_other_command_types_without_holding_delivery() {
        let mut budget = crate::command_budget::CommandBudget::default();
        for reason in [
            "Physical modifier conflicts with native activity",
            "Requested ability or modifier key is physically held",
            "Physical key conflicts with camp return",
            "Physical ability or modifier input conflicts with selection",
            "Physical modifier conflicts with native activity (held: Alt)",
            "Physical key conflicts with camp return (held: Shift+W)",
            "Requested ability or modifier key is physically held (held: Ctrl+2)",
        ] {
            let mut started = true;
            native_action_result(
                crate::native_bridge::NativeActionResult::Guarded(reason.into()),
                &mut started,
                &mut budget,
                "test",
            );
            assert!(!started);
            assert!(!budget.movement_ready(Instant::now() + Duration::from_secs(1)));
            assert!(budget.movement_ready(Instant::now() + Duration::from_secs(2)));
            assert!(!budget.ready(Instant::now() + Duration::from_secs(1)));
            assert!(budget.ready(Instant::now() + Duration::from_secs(2)));
        }
    }

    #[test]
    fn observation_grace_extends_only_for_idle_activity() {
        assert_eq!(
            observation_grace(false, InputMode::Activity, false),
            Duration::ZERO
        );
        assert_eq!(
            observation_grace(true, InputMode::Activity, false),
            IDLE_ACTIVITY_OBSERVATION_GAP
        );
        assert_eq!(
            observation_grace(true, InputMode::Activity, true),
            Duration::from_secs(2)
        );
        assert_eq!(
            observation_grace(true, InputMode::Camp, false),
            Duration::from_secs(2)
        );
        assert_eq!(
            observation_grace(true, InputMode::Combat, false),
            Duration::from_secs(2)
        );
    }

    #[test]
    fn physical_conflict_tracker_warns_after_threshold_throttles_and_resets() {
        let mut tracker = PhysicalConflictTracker::default();
        let start = Instant::now();
        let mut now = start;
        assert_eq!(tracker.record_conflict("movement", now), None);
        for _ in 0..7 {
            now += Duration::from_secs(2);
            // Unrelated activity completion must not clear a movement streak.
            tracker.record_success("activity");
            assert_eq!(tracker.record_conflict("movement", now), None);
        }
        now += Duration::from_secs(2);
        assert_eq!(
            tracker.record_conflict("movement", now),
            Some((now.duration_since(start), true))
        );
        // Keeps reporting active warning for UI status while throttling logs.
        let warn_at = now;
        while now.duration_since(warn_at) < PHYSICAL_CONFLICT_WARN_INTERVAL - Duration::from_secs(2)
        {
            now += Duration::from_secs(2);
            tracker.record_success("activity");
            assert_eq!(
                tracker.record_conflict("movement", now),
                Some((now.duration_since(start), false))
            );
        }
        now += Duration::from_secs(2);
        assert_eq!(
            tracker.record_conflict("movement", now),
            Some((now.duration_since(start), true))
        );
        // A gap longer than PHYSICAL_CONFLICT_MAX_GAP resets the streak so a fresh
        // 15s of conflicts is required before warning again (not blocked by old last_warn).
        now += PHYSICAL_CONFLICT_MAX_GAP + Duration::from_secs(1);
        let post_gap = now;
        assert_eq!(tracker.record_conflict("movement", now), None);
        for _ in 0..7 {
            now += Duration::from_secs(2);
            assert_eq!(tracker.record_conflict("movement", now), None);
        }
        now += Duration::from_secs(2);
        assert_eq!(
            tracker.record_conflict("movement", now),
            Some((now.duration_since(post_gap), true))
        );
        // Matching action completion clears only its own streak and last_warn.
        tracker.record_success("movement");
        now += Duration::from_secs(1);
        assert_eq!(tracker.record_conflict("movement", now), None);
        // Mixed cast conflict + repeated movement successes must not leak time.
        let mut mixed = PhysicalConflictTracker::default();
        let t0 = Instant::now();
        assert_eq!(mixed.record_conflict("cast", t0), None);
        for step in [2, 6, 10, 14, 18] {
            let at = t0 + Duration::from_secs(step);
            assert_eq!(mixed.record_conflict("movement", at), None);
            mixed.record_success("movement");
        }
    }
    #[test]
    fn native_guarded_ack_cools_down_but_completed_or_unknown_dispatch_stays_uncertain() {
        let mut started = true;
        let mut budget = crate::command_budget::CommandBudget::default();
        assert!(
            native_action_result(
                crate::native_bridge::NativeActionResult::Guarded(
                    "Dispatch target outside declared range".into()
                ),
                &mut started,
                &mut budget,
                "cast"
            )
            .is_some()
        );
        assert_eq!(guard_failure(false, started), State::CoolingDown);
        started = true;
        assert!(
            native_action_result(
                crate::native_bridge::NativeActionResult::Completed,
                &mut started,
                &mut budget,
                "cast"
            )
            .is_none()
        );
        assert_eq!(guard_failure(false, started), State::Blocked);
        assert_eq!(guard_failure(true, false), State::Blocked);
    }
    #[test]
    fn recovery_never_clears_unknown_results_and_stop_invalidates_extracted_arm_requests() {
        let _serial = LEASE_TEST.lock().unwrap();
        let shared = Arc::new(Shared {
            experimental: true,
            arm_epoch: std::sync::atomic::AtomicU64::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            replan_rules: Mutex::new(std::collections::BTreeSet::new()),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let runtime = Runtime {
            shared: shared.clone(),
            worker: None,
        };
        let update = arm_fixture(Instant::now());
        let deadline = Instant::now() + Duration::from_secs(10);
        assert!(runtime.arm_with_update(update.config.clone(), update.snapshot.clone(), deadline));
        let (_, generation, epoch) = shared.mailbox.lock().unwrap().arm_request.take().unwrap();
        assert!(arm_request_current(&shared, generation, epoch, false));
        assert!(!arm_request_current(&shared, generation, epoch, true));
        runtime.pause();
        assert!(shared.stop.load(Ordering::Acquire));
        assert!(accept_hotkey_reset(&shared, generation, epoch).is_none());
        assert!(!arm_request_current(&shared, generation, epoch, false));
        assert!(!runtime.arm_with_update(update.config.clone(), update.snapshot.clone(), deadline));
        {
            let mut m = shared.mailbox.lock().unwrap();
            m.pause = false;
        }
        publish(
            &shared,
            guard_failure(true, false),
            "Cooldown confirmation unknown",
        );
        runtime.update(update.config.clone(), None, None);
        publish(&shared, State::CoolingDown, "New healthy context");
        assert_eq!(
            runtime.fault().unwrap().reason,
            "Cooldown confirmation unknown"
        );
        assert!(!runtime.arm_with_update(update.config.clone(), update.snapshot.clone(), deadline));
        runtime.stop();
        assert!(shared.mailbox.lock().unwrap().arm_request.is_none());
        assert!(runtime.fault().is_some());
        {
            let mut m = shared.mailbox.lock().unwrap();
            m.stop = false;
        }
        let before_reset = shared.arm_epoch.load(Ordering::Acquire);
        let hotkey_epoch = accept_hotkey_reset(&shared, generation, before_reset).unwrap();
        assert!(runtime.fault().is_none());
        assert!(arm_request_current(
            &shared,
            generation,
            hotkey_epoch,
            false
        ));
        runtime.reset_fault();
        assert!(!arm_request_current(
            &shared,
            generation,
            hotkey_epoch,
            false
        ));
        assert!(!arm_request_current(&shared, generation, epoch, false));
        assert!(runtime.arm_with_update(update.config.clone(), update.snapshot.clone(), deadline));
        emergency_stop();
        assert!(!runtime.arm_at_generation(update.config, update.snapshot, deadline, generation));
        assert_eq!(guard_failure(false, false), State::CoolingDown);
        assert_eq!(guard_failure(false, true), State::Blocked);
        assert_eq!(guard_failure(true, false), State::Blocked);
        assert_eq!(guard_failure(true, true), State::Blocked);
    }
    #[test]
    fn arm_request_is_atomic_with_permission_keeps_its_deadline_and_is_cleared_by_stop() {
        let _serial = LEASE_TEST.lock().unwrap();
        let shared = Arc::new(Shared {
            experimental: true,
            arm_epoch: std::sync::atomic::AtomicU64::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            replan_rules: Mutex::new(std::collections::BTreeSet::new()),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let runtime = Runtime {
            shared: shared.clone(),
            worker: None,
        };
        assert!(shared.mailbox.lock().unwrap().arm_request.is_none());
        let update = arm_fixture(Instant::now());
        let original_deadline = Instant::now() + Duration::from_secs(12);
        runtime.arm_with_update(
            update.config.clone(),
            update.snapshot.clone(),
            original_deadline,
        );
        {
            let mailbox = shared.mailbox.lock().unwrap();
            let (deadline, generation, epoch) = mailbox.arm_request.unwrap();
            assert_eq!(epoch, shared.arm_epoch.load(Ordering::Acquire));
            assert_eq!(deadline, original_deadline);
            assert_eq!(generation, cancellation_generation());
            let latest = mailbox.latest.as_ref().unwrap();
            assert!(latest.config.enabled);
            assert_eq!(latest.config, update.config);
            assert_eq!(
                latest.snapshot.as_ref().unwrap().binding,
                update.snapshot.as_ref().unwrap().binding
            );
        }
        let update = arm_fixture(Instant::now());
        runtime.update(update.config.clone(), update.snapshot.clone(), None);
        let mut next = update.snapshot.unwrap();
        next.binding.session += 1;
        runtime.update(update.config, Some(next), None);
        assert!(shared.authorization_epoch.load(Ordering::Acquire) >= 2);
        runtime.stop();
        assert!(shared.mailbox.lock().unwrap().arm_request.is_none());
    }
    #[test]
    fn baseline_can_arm_without_firing_intent_but_unknown_exact_proof_cannot() {
        let now = Instant::now();
        let mut u = arm_fixture(now);
        assert!(u.intent.is_none());
        assert!(arm_eligible(&u, now).is_ok());
        u.snapshot.as_mut().unwrap().player.actions[0].action = None;
        assert!(arm_eligible(&u, now).is_err());
        let mut u = arm_fixture(now);
        u.snapshot.as_mut().unwrap().player.actions[0].ready = None;
        assert!(arm_eligible(&u, now).is_err());
        let mut u = arm_fixture(now);
        u.snapshot.as_mut().unwrap().player.gameplay = None;
        assert!(arm_eligible(&u, now).is_err());
    }
    #[test]
    fn armed_idle_context_can_wait_for_action_evidence_without_authorizing_input() {
        let now = Instant::now();
        let mut update = arm_fixture(now);
        update.snapshot.as_mut().unwrap().player.actions.clear();
        assert!(arm_eligible(&update, now).is_err());
        let snapshot = context_valid(&update, now).unwrap();
        assert!(
            pending_intent(&update, snapshot, &BTreeMap::new(), now)
                .unwrap()
                .is_none()
        );
        update.snapshot.as_mut().unwrap().player.gameplay = None;
        assert!(context_valid(&update, now).is_err());
        let update = arm_fixture(now);
        assert!(context_valid(&update, now + Duration::from_secs(1)).is_err());
    }
    #[test]
    fn target_gap_can_arm_a_proven_binding_but_cannot_propose_or_dispatch() {
        let now = Instant::now();
        let mut update = arm_fixture(now);
        update.config.rules[0].predicate = crate::combat::Predicate::TargetHostile;
        update.config.rules[0].action.targeted = true;
        let snapshot = update.snapshot.as_mut().unwrap();
        let action = &mut snapshot.player.actions[0];
        action.action = Some(update.config.rules[0].action.clone());
        action.range = None;
        action.targetless = None;
        assert!(arm_eligible(&update, now).is_ok());
        let snapshot = update.snapshot.as_ref().unwrap();
        assert!(
            crate::combat::Evaluator::default()
                .evaluate(&update.config, snapshot, now)
                .intent
                .is_none()
        );
        assert!(
            pending_intent(&update, snapshot, &BTreeMap::new(), now)
                .unwrap()
                .is_none()
        );
        update.snapshot.as_mut().unwrap().player.actions[0].action = None;
        assert!(arm_eligible(&update, now).is_err());
    }
    #[test]
    fn stale_or_mixed_baseline_and_changed_mapping_cannot_arm() {
        let now = Instant::now();
        let mut u = arm_fixture(now);
        assert!(arm_eligible(&u, now + Duration::from_secs(1)).is_err());
        u.config.rules[0].action.keys = vec!["2".into()];
        assert!(arm_eligible(&u, now).is_err());
        let mut u = arm_fixture(now);
        u.snapshot.as_mut().unwrap().player.actions[0]
            .range
            .as_mut()
            .unwrap()
            .observed_at = now + Duration::from_millis(1);
        assert!(arm_eligible(&u, now).is_err());
        let mut u = arm_fixture(now);
        u.snapshot.as_mut().unwrap().binding.profile = "combat-observe-v1".into();
        assert!(arm_eligible(&u, now).is_err());
    }
    #[test]
    fn failed_capture_never_dispatches_or_extends_the_last_valid_context_deadline() {
        let now = Instant::now();
        let mut update = arm_fixture(now);
        let mut deadline = None;
        assert!(
            armed_context(&update, &mut deadline, now)
                .unwrap()
                .is_some()
        );
        let expires = deadline.unwrap();
        let saved = update.snapshot.take();
        for ms in [50, 100, 200] {
            assert!(
                armed_context(&update, &mut deadline, now + Duration::from_millis(ms))
                    .unwrap()
                    .is_none()
            );
            assert_eq!(deadline, Some(expires));
        }
        assert!(armed_context(&update, &mut deadline, expires).is_err());
        update.snapshot = saved;
        update
            .snapshot
            .as_mut()
            .unwrap()
            .player
            .gameplay
            .as_mut()
            .unwrap()
            .value = false;
        assert!(armed_context(&update, &mut deadline, now).is_err());
        assert_eq!(deadline, Some(expires));
        update
            .snapshot
            .as_mut()
            .unwrap()
            .player
            .gameplay
            .as_mut()
            .unwrap()
            .value = true;
        assert!(armed_context(&update, &mut deadline, expires).is_err());
    }
    #[test]
    fn experimental_gaps_inhibit_inputs_without_extending_confirmation_deadlines() {
        let now = Instant::now();
        let mut update = arm_fixture(now);
        let mut deadline = None;
        assert!(
            armed_context_with_gap(&update, &mut deadline, now, Duration::from_secs(2))
                .unwrap()
                .is_some()
        );
        let original = deadline;
        let pending = Confirmation::new(
            update.snapshot.as_ref().unwrap(),
            ConfirmationKind::Cooldown(2),
            now,
        );
        update.snapshot = None;
        for ms in [400, 800, 1500] {
            assert!(
                armed_context_with_gap(
                    &update,
                    &mut deadline,
                    now + Duration::from_millis(ms),
                    Duration::from_secs(2)
                )
                .unwrap()
                .is_none()
            );
            assert_eq!(deadline, original);
        }
        let mut fresh = arm_fixture(now + Duration::from_millis(1500));
        fresh.snapshot.as_mut().unwrap().sequence = 2;
        assert!(
            armed_context_with_gap(
                &fresh,
                &mut deadline,
                now + Duration::from_millis(1500),
                Duration::from_secs(2)
            )
            .unwrap()
            .is_some()
        );
        assert!(deadline.unwrap() > pending.deadline);
        assert!(
            pending
                .check_deadline(now + Duration::from_secs(2))
                .is_err()
        );
        fresh.snapshot.as_mut().unwrap().player.gameplay = None;
        assert!(
            armed_context_with_gap(
                &fresh,
                &mut deadline,
                now + Duration::from_millis(1600),
                Duration::from_secs(2)
            )
            .unwrap()
            .is_none()
        );
        for ms in [1700, 2500, 3400] {
            let mut unknown = arm_fixture(now + Duration::from_millis(ms));
            unknown.snapshot.as_mut().unwrap().player.gameplay = None;
            let saved = deadline;
            assert!(
                armed_context_with_gap(
                    &unknown,
                    &mut deadline,
                    now + Duration::from_millis(ms),
                    Duration::from_secs(2)
                )
                .unwrap()
                .is_none()
            );
            assert_eq!(deadline, saved);
        }
        let mut unsafe_context = arm_fixture(now + Duration::from_millis(3400));
        unsafe_context
            .snapshot
            .as_mut()
            .unwrap()
            .player
            .gameplay
            .as_mut()
            .unwrap()
            .value = false;
        assert!(
            armed_context_with_gap(
                &unsafe_context,
                &mut deadline,
                now + Duration::from_millis(3400),
                Duration::from_secs(2)
            )
            .is_err()
        );
        update.snapshot = arm_fixture(now).snapshot;
        assert!(
            armed_context_with_gap(
                &update,
                &mut deadline,
                now + Duration::from_millis(1800),
                Duration::from_secs(2)
            )
            .unwrap()
            .is_none()
        );
        assert!(
            armed_context_with_gap(
                &update,
                &mut deadline,
                now + Duration::from_secs(4),
                Duration::from_secs(2)
            )
            .is_err()
        );
    }
    #[test]
    fn consumed_intent_expiry_does_not_stop_the_armed_observation_loop() {
        let now = Instant::now();
        let mut update = arm_fixture(now);
        let snapshot = update.snapshot.as_mut().unwrap();
        let proof = &mut snapshot.player.actions[0];
        for field in [&mut proof.ready, &mut proof.range, &mut proof.cue] {
            field.as_mut().unwrap().value = true;
        }
        update.intent = crate::combat::Evaluator::default()
            .evaluate(&update.config, snapshot, now)
            .intent;
        let snapshot = update.snapshot.as_ref().unwrap();
        let intent = update.intent.as_ref().unwrap();
        let mut consumed = BTreeMap::new();
        assert!(
            pending_intent(&update, snapshot, &consumed, now)
                .unwrap()
                .is_some()
        );
        let expired = intent.expires_at + Duration::from_millis(1);
        assert!(arm_eligible(&update, expired).is_ok());
        assert!(pending_intent(&update, snapshot, &consumed, expired).is_err());
        consumed.insert(intent.rule_id, intent.sequence);
        assert!(
            pending_intent(&update, snapshot, &consumed, expired)
                .unwrap()
                .is_none()
        );
        // A newer request is still checked; consumption cannot bypass expiry.
        update.intent.as_mut().unwrap().sequence += 1;
        assert!(pending_intent(&update, snapshot, &consumed, expired).is_err());
    }
    #[test]
    fn latest_mailbox_stop_and_join_do_not_depend_on_reader_or_desktop() {
        let _serial = LEASE_TEST.lock().unwrap();
        let shared = Arc::new(Shared {
            experimental: false,
            arm_epoch: std::sync::atomic::AtomicU64::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            replan_rules: Mutex::new(std::collections::BTreeSet::new()),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || wait_shutdown(&worker_shared));
        let runtime = Runtime {
            shared: shared.clone(),
            worker: Some(worker),
        };
        runtime.update(Config::default(), None, None);
        let first_epoch = shared.authorization_epoch.load(Ordering::Acquire);
        runtime.update(Config::default(), None, None);
        assert_eq!(
            shared.authorization_epoch.load(Ordering::Acquire),
            first_epoch
        );
        runtime.update(
            Config {
                version: 2,
                ..Config::default()
            },
            None,
            None,
        );
        assert_eq!(
            shared.authorization_epoch.load(Ordering::Acquire),
            first_epoch + 1
        );
        let mut update = arm_fixture(Instant::now());
        runtime.update(update.config.clone(), update.snapshot.clone(), None);
        let selected_epoch = shared.authorization_epoch.load(Ordering::Acquire);
        update.snapshot.as_mut().unwrap().binding.pid += 1;
        runtime.update(update.config, update.snapshot, None);
        assert_ne!(
            shared.authorization_epoch.load(Ordering::Acquire),
            selected_epoch
        );
        runtime.update(
            Config {
                version: 2,
                ..Config::default()
            },
            None,
            None,
        );
        assert_eq!(
            shared
                .mailbox
                .lock()
                .unwrap()
                .latest
                .as_ref()
                .unwrap()
                .config
                .version,
            2
        );
        let broker_generation = cancellation_generation();
        runtime.stop();
        assert_eq!(cancellation_generation(), broker_generation);
        assert!(shared.stop.load(Ordering::Acquire));
        drop(runtime); // Joins while no reader, UI, or desktop can make progress.
        assert!(shared.mailbox.lock().unwrap().shutdown);
    }
    #[test]
    fn move_authorization_epoch_ignores_transient_none_but_bumps_on_real_changes() {
        let _serial = LEASE_TEST.lock().unwrap();
        let shared = Arc::new(Shared {
            experimental: true,
            arm_epoch: std::sync::atomic::AtomicU64::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            replan_rules: Mutex::new(std::collections::BTreeSet::new()),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        });
        let worker_shared = shared.clone();
        let worker = thread::spawn(move || wait_shutdown(&worker_shared));
        let runtime = Runtime {
            shared: shared.clone(),
            worker: Some(worker),
        };
        let mut update = arm_fixture(Instant::now());
        runtime.update(update.config.clone(), update.snapshot.clone(), None);
        let auth0 = shared.authorization_epoch.load(Ordering::Acquire);
        let move0 = shared.move_authorization_epoch.load(Ordering::Acquire);
        // Transient None snapshot cancels combat authorization, keeps move epoch stable.
        runtime.update(update.config.clone(), None, None);
        assert_eq!(
            shared.authorization_epoch.load(Ordering::Acquire),
            auth0 + 1
        );
        assert_eq!(
            shared.move_authorization_epoch.load(Ordering::Acquire),
            move0
        );
        // Same binding returning clears auth change without bumping move epoch.
        runtime.update(update.config.clone(), update.snapshot.clone(), None);
        assert_eq!(
            shared.authorization_epoch.load(Ordering::Acquire),
            auth0 + 2
        );
        assert_eq!(
            shared.move_authorization_epoch.load(Ordering::Acquire),
            move0
        );
        // A changed binding after a transient None MUST bump move epoch.
        runtime.update(update.config.clone(), None, None);
        update.snapshot.as_mut().unwrap().binding.context_generation += 1;
        runtime.update(update.config.clone(), update.snapshot.clone(), None);
        assert_eq!(
            shared.move_authorization_epoch.load(Ordering::Acquire),
            move0 + 1
        );
        // Config change MUST bump move epoch even with None snapshot.
        let mut cfg = update.config.clone();
        cfg.version += 1;
        runtime.update(cfg, None, None);
        assert_eq!(
            shared.move_authorization_epoch.load(Ordering::Acquire),
            move0 + 2
        );
        drop(runtime);
    }
    #[test]
    fn authorization_change_reason_identifies_changed_field() {
        let now = Instant::now();
        let u = arm_fixture(now);
        let b = u.snapshot.as_ref().unwrap().binding.clone();
        let prev = (u.config.clone(), Some(b.clone()), InputMode::Combat);
        assert_eq!(
            authorization_change_reason(None, InputMode::Combat, &u.config, Some(&b)),
            Some("initial")
        );
        assert_eq!(
            authorization_change_reason(Some(&prev), InputMode::Combat, &u.config, Some(&b)),
            None
        );
        assert_eq!(
            authorization_change_reason(Some(&prev), InputMode::Camp, &u.config, Some(&b)),
            Some("mode")
        );
        assert_eq!(
            authorization_change_reason(Some(&prev), InputMode::Combat, &u.config, None),
            Some("binding_none")
        );
        let mut b2 = b.clone();
        b2.context_generation += 1;
        assert_eq!(
            authorization_change_reason(Some(&prev), InputMode::Combat, &u.config, Some(&b2)),
            Some("binding_context")
        );
        let mut cfg = u.config.clone();
        cfg.version += 1;
        assert_eq!(
            authorization_change_reason(Some(&prev), InputMode::Combat, &cfg, Some(&b)),
            Some("config")
        );
    }
    #[test]
    fn ownership_and_preemption_require_cleanup() {
        let _serial = LEASE_TEST.lock().unwrap();
        let a = reserve(Owner::Broker).unwrap();
        assert_eq!(owner(), Some(Owner::Broker));
        assert!(reserve(Owner::Combat).is_err());
        emergency_stop();
        assert!(a.cancelled());
        assert!(reserve(Owner::Combat).is_err()); // No stealing during cleanup.
        drop(a);
        let b = reserve(Owner::Combat).unwrap();
        assert!(!b.cancelled());
        drop(b);
        assert_eq!(owner(), None);
    }
    #[test]
    fn held_shortcut_does_not_arm() {
        let mut edge = Edge::default();
        assert!(!edge.update(true, false));
        assert!(!edge.update(false, true));
        assert!(edge.update(true, false));
        assert!(!edge.update(true, false));
    }
    #[test]
    fn console_switch_chords_cannot_arm_or_stop_combat() {
        assert!(shortcut_chord(true, true, false));
        assert!(!shortcut_chord(true, false, true));
        assert!(!shortcut_chord(true, true, true));
        assert!(!shortcut_chord(false, true, false));
    }
    #[test]
    fn shortcuts_and_held_actions_are_rejected() {
        let mut a = Action {
            kind: ActionKind::Attack,
            primitive: Primitive::Tap,
            keys: vec!["Mouse1".into()],
            duration_ms: 0,
            contract_revision: 1,
            targeted: true,
        };
        assert!(primitive_valid(&a).is_ok());
        a.keys = vec!["Alt".into()];
        assert!(primitive_valid(&a).is_err());
        a.keys = vec!["Mouse1".into()];
        a.primitive = Primitive::Hold;
        assert!(primitive_valid(&a).is_err());
        a.primitive = Primitive::Tap;
        a.duration_ms = 1001;
        assert!(primitive_valid(&a).is_err());
    }
    #[test]
    fn status_queue_is_bounded_and_latest_mailbox_replaces() {
        let shared = Shared {
            experimental: false,
            arm_epoch: std::sync::atomic::AtomicU64::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            move_authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            replan_rules: Mutex::new(std::collections::BTreeSet::new()),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        };
        for n in 0..100 {
            publish(&shared, State::CoolingDown, n.to_string());
        }
        let m = shared.mailbox.lock().unwrap();
        assert_eq!(m.events.len(), 32);
        assert_eq!(m.status.reason, "99");
    }
}
