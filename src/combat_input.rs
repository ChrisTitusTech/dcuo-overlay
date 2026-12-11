//! Exclusive desktop ownership and a fail-closed combat execution worker.
//!
//! OS delivery is not game acceptance. Only bounded taps are implemented;
//! holds/chords remain blocked pending process-failure release evidence.
use crate::combat::{Action, ActionKind, Binding, Config, Intent, Primitive, Snapshot};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, AtomicU32, Ordering},
    },
    thread::{self, JoinHandle},
    time::{Duration, Instant},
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
#[derive(Clone)]
struct Update {
    config: Config,
    snapshot: Option<Snapshot>,
    intent: Option<Intent>,
}
#[derive(Default)]
struct Mailbox {
    authorization: Option<(Config, Option<Binding>)>,
    latest: Option<Update>,
    stop: bool,
    arm_request: Option<(Instant, u64)>,
    shutdown: bool,
    status: Status,
    events: VecDeque<Status>,
}
struct Shared {
    experimental: bool,
    casts_remaining: AtomicU32,
    authorization_epoch: std::sync::atomic::AtomicU64,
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
        Self::create(false, 0)
    }
    /// Session-only exception, never persisted or enabled by the normal constructor.
    pub fn new_experimental(max_casts: u32) -> Self {
        Self::create(true, max_casts.clamp(1, 8))
    }
    fn create(experimental: bool, max_casts: u32) -> Self {
        let shared = Arc::new(Shared {
            experimental,
            casts_remaining: AtomicU32::new(max_casts),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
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
        self.submit(config, snapshot, intent, None);
    }
    /// Publish permission and the deliberate arm request in one mailbox operation.
    /// The caller's original deadline is retained while observations connect.
    pub fn arm_with_update(&self, config: Config, snapshot: Option<Snapshot>, deadline: Instant) {
        self.submit(config, snapshot, None, Some(deadline));
    }
    fn submit(
        &self,
        config: Config,
        snapshot: Option<Snapshot>,
        intent: Option<Intent>,
        arm_deadline: Option<Instant>,
    ) {
        let intent = snapshot.as_ref().and(intent);
        if let Ok(mut m) = self.shared.mailbox.lock() {
            let binding = snapshot.as_ref().map(|s| s.binding.clone());
            if m.authorization
                .as_ref()
                .is_none_or(|(old_config, old_binding)| {
                    old_config != &config || old_binding != &binding
                })
            {
                self.shared
                    .authorization_epoch
                    .fetch_add(1, Ordering::AcqRel);
                m.authorization = Some((config.clone(), binding));
            }
            m.latest = Some(Update {
                config,
                snapshot,
                intent,
            });
            if let Some(deadline) = arm_deadline {
                m.arm_request = Some((deadline, cancellation_generation()));
            }
        }
        self.shared.wake.notify_one();
    }
    pub fn casts_remaining(&self) -> Option<u32> {
        self.shared
            .experimental
            .then(|| self.shared.casts_remaining.load(Ordering::Acquire))
    }
    #[cfg(all(test, feature = "window"))]
    pub(crate) fn experimental_without_worker(remaining: u32) -> Self {
        Self {
            shared: Arc::new(Shared {
                experimental: true,
                casts_remaining: AtomicU32::new(remaining),
                authorization_epoch: std::sync::atomic::AtomicU64::new(0),
                mailbox: Mutex::new(Mailbox::default()),
                wake: Condvar::new(),
                stop: AtomicBool::new(false),
            }),
            worker: None,
        }
    }
    pub fn stop(&self) {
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
        if m.status != status {
            if std::env::var_os("DCUO_COMBAT_TRACE").as_deref() == Some(std::ffi::OsStr::new("1")) {
                eprintln!("combat input: {:?}: {}", status.state, status.reason);
            }
            m.status = status.clone();
            if m.events.len() == 32 {
                m.events.pop_front();
            }
            m.events.push_back(status);
        }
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

fn spend_cast(remaining: &AtomicU32) -> Result<(), String> {
    remaining
        .fetch_update(Ordering::AcqRel, Ordering::Acquire, |n| n.checked_sub(1))
        .map(|_| ())
        .map_err(|_| "Experimental cast budget exhausted".into())
}
#[derive(Clone, Copy)]
enum ConfirmationKind {
    Target(crate::combat::EntityKey),
    Cooldown(u8),
}
struct Confirmation {
    kind: ConfirmationKind,
    binding: Binding,
    sequence: u64,
    sent: Instant,
    deadline: Instant,
}
impl Confirmation {
    fn new(snapshot: &Snapshot, kind: ConfirmationKind, sent: Instant) -> Self {
        Self {
            kind,
            binding: snapshot.binding.clone(),
            sequence: snapshot.sequence,
            sent,
            deadline: sent + Duration::from_secs(2),
        }
    }
    fn check_deadline(&self, now: Instant) -> Result<(), String> {
        if now >= self.deadline {
            return Err("Native postcondition timeout; experimental execution stopped".into());
        }
        Ok(())
    }
    fn check(&self, config: &Config, snapshot: &Snapshot, now: Instant) -> Result<bool, String> {
        self.check_deadline(now)?;
        if snapshot.binding != self.binding {
            return Err("Native postcondition session changed".into());
        }
        if snapshot.sequence <= self.sequence || snapshot.capture_start <= self.sent {
            return Ok(false);
        }
        match self.kind {
            ConfirmationKind::Target(expected) => {
                if snapshot.player.current_target.is_none() {
                    return Ok(false);
                }
                let current = observed(&snapshot.player.current_target, config, snapshot, now)
                    .ok_or("Selected target observation unknown or stale")?;
                if *current != expected {
                    return Err("Unexpected native selected target".into());
                }
                Ok(true)
            }
            ConfirmationKind::Cooldown(slot) => {
                let mut matches = snapshot
                    .player
                    .abilities
                    .iter()
                    .filter(|ability| ability.slot == slot);
                let Some(ability) = matches.next() else {
                    return Ok(false);
                };
                if matches.next().is_some() {
                    return Err("Native cooldown confirmation ambiguous".into());
                }
                let Some(cooldown) = observed(&ability.cooldown_ms, config, snapshot, now) else {
                    return Ok(false);
                };
                Ok(*cooldown > 0)
            }
        }
    }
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
    let mut deliberate_request = false;
    let mut arm_generation = cancellation_generation();
    loop {
        let (update, stop, shutdown, request) = match shared.mailbox.lock() {
            Ok(mut m) => {
                let u = m.latest.take();
                let s = m.stop;
                m.stop = false;
                (u, s, m.shutdown, m.arm_request.take())
            }
            Err(_) => break,
        };
        if shutdown {
            break;
        }
        if stop {
            native = None;
            pending_arm = None;
            pending = None;
            deliberate_request = false;
            armed = false;
            lease = None;
            current = None;
            context_deadline = None;
            publish(
                &shared,
                State::Stopped,
                "Stopped; deliberate fresh arm required",
            );
        }
        if let Some(u) = update {
            let fingerprint = serde_json::to_string(&u.config).ok();
            // A failed optional capture does not establish a new session. Its
            // authorization epoch still cancels in-flight dispatch, and below
            // it inhibits all input until fresh same-context evidence returns.
            let next_binding = u
                .snapshot
                .as_ref()
                .map(|s| s.binding.clone())
                .or_else(|| binding.clone());
            if config != fingerprint || binding != next_binding {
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
                pending = None;
                armed = false;
                lease = None;
                consumed.clear();
                context_deadline = None;
                publish(
                    &shared,
                    State::Disarmed,
                    "Configuration or session changed; fresh arm required",
                );
            }
            config = fingerprint;
            binding = next_binding;
            current = Some(u);
        }
        if let Some((deadline, generation)) = request
            && generation == cancellation_generation()
            && !armed
        {
            pending_arm = Some(deadline);
            arm_generation = generation;
            deliberate_request = true;
            shared.stop.store(false, Ordering::Release);
            publish(
                &shared,
                State::Disarmed,
                "Arm requested; waiting for focused fresh gameplay",
            );
        }
        if pending_arm.is_some() && arm_generation != cancellation_generation() {
            pending_arm = None;
            deliberate_request = false;
        }
        match backend.hotkeys() {
            Ok((_, true)) => {
                emergency_stop();
                shared.stop.store(true, Ordering::Release);
                pending_arm = None;
                pending = None;
                deliberate_request = false;
                armed = false;
                lease = None;
                current = None;
                context_deadline = None;
                native = None;
                publish(&shared, State::Stopped, "Emergency Stop");
            }
            Ok((true, false)) if !armed => {
                let focused = binding
                    .as_ref()
                    .ok_or_else(|| "Combat snapshot unavailable".to_string())
                    .and_then(|binding| backend.validate(binding));
                match focused {
                    Ok(()) => {
                        pending_arm = Some(Instant::now() + Duration::from_secs(2));
                        deliberate_request = false;
                        arm_generation = cancellation_generation();
                        publish(
                            &shared,
                            State::Disarmed,
                            "Arm requested; release the shortcut",
                        );
                    }
                    Err(e) => {
                        pending_arm = None;
                        publish(&shared, State::Blocked, e);
                    }
                }
            }
            Err(e) => {
                pending_arm = None;
                pending = None;
                deliberate_request = false;
                native = None;
                armed = false;
                lease = None;
                publish(&shared, State::Blocked, e);
            }
            _ => {}
        }
        if let Some(deadline) = pending_arm {
            let focused = binding
                .as_ref()
                .ok_or_else(|| "Game binding unavailable".to_string())
                .and_then(|binding| backend.validate(binding));
            if Instant::now() >= deadline {
                pending_arm = None;
                publish(
                    &shared,
                    State::Blocked,
                    "Arm request expired; release shortcut and retry with valid gameplay context",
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
                        if !crate::native_game::PAIR_LIFETIME_PROVEN && !shared.experimental {
                            return Err(
                                "Native activation blocked: lifetime/release contract unvalidated"
                                    .into(),
                            );
                        }
                        if shared.experimental
                            && shared.casts_remaining.load(Ordering::Acquire) == 0
                        {
                            pending_arm = None;
                            return Err("Experimental cast budget exhausted".into());
                        }
                        let (s, action) = arm_eligible(u, Instant::now())?;
                        backend.validate(&s.binding)?;
                        backend.supported(action)?;
                        if shared.experimental && !matches!(action.kind, ActionKind::Ability(2 | 3))
                        {
                            pending_arm = None;
                            return Err("Experimental session allows only ability slots 2/3".into());
                        }
                        if native.is_none() {
                            shared.stop.store(false, Ordering::Release);
                            publish(
                                &shared,
                                State::Disarmed,
                                "Starting native ability bridge; no events requested",
                            );
                            let connect = if shared.experimental {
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
                                    || backend.validate(&s.binding).is_err()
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
                        reserve(Owner::Combat)
                    });
                match result {
                    Ok(l) => {
                        pending_arm = None;
                        lease = Some(l);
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
                            publish(&shared, State::Disarmed, format!("Waiting to arm: {e}"));
                        } else {
                            publish(&shared, State::Blocked, e);
                        }
                    }
                }
            }
        }
        if armed {
            let valid: Result<(), String> = current
                .as_ref()
                .ok_or_else(|| "Observation unavailable".into())
                .and_then(|u| {
                    let l = lease.as_ref().ok_or("Input lease missing")?;
                    if l.cancelled() || shared.stop.load(Ordering::Acquire) {
                        return Err("Stop requested".into());
                    }
                    backend.validate(binding.as_ref().ok_or("Game binding unavailable")?)?;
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
                        if shared.experimental {
                            Duration::from_secs(2)
                        } else {
                            Duration::ZERO
                        },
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
                        if confirmation.check(&u.config, s, Instant::now())? {
                            let reason = match confirmation.kind {
                                ConfirmationKind::Cooldown(slot) => {
                                    format!("Confirmed native slot {slot} cooldown")
                                }
                                ConfirmationKind::Target(_) => {
                                    "Confirmed native hostile target selection".into()
                                }
                            };
                            pending = None;
                            if shared.experimental
                                && shared.casts_remaining.load(Ordering::Acquire) == 0
                            {
                                return Err(
                                    "Experimental cast budget exhausted after confirmed cooldown"
                                        .into(),
                                );
                            }
                            publish(&shared, State::Armed, reason);
                        }
                        return Ok(());
                    }
                    if u.config.auto_target && s.player.current_target.is_none() {
                        let epoch = shared.authorization_epoch.load(Ordering::Acquire);
                        if let Some(candidate) =
                            crate::combat_targeting::candidate(&u.config, s, Instant::now())?
                        {
                            let mailbox =
                                shared.mailbox.lock().map_err(|_| "Input mailbox fault")?;
                            if mailbox.stop || mailbox.shutdown {
                                return Err("Target selection stopped before dispatch".into());
                            }
                            if let Some(latest) = &mailbox.latest {
                                let snapshot = latest
                                    .snapshot
                                    .as_ref()
                                    .ok_or("Selection observation unavailable")?;
                                let next = crate::combat_targeting::candidate(
                                    &latest.config,
                                    snapshot,
                                    Instant::now(),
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
                            publish(
                                &shared,
                                State::Executing,
                                "Selecting one native hostile target; awaiting fresh confirmation",
                            );
                            native
                                .as_mut()
                                .ok_or("Native target bridge unavailable")?
                                .select_target(&u.config, &candidate, || {
                                    if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                        emergency_stop();
                                        shared.stop.store(true, Ordering::Release);
                                    }
                                    shared.stop.load(Ordering::Acquire)
                                        || l.cancelled()
                                        || shared.authorization_epoch.load(Ordering::Acquire)
                                            != epoch
                                        || Instant::now() >= candidate.expires_at
                                        || backend.validate(&s.binding).is_err()
                                })?;
                            pending = Some(Confirmation::new(
                                s,
                                ConfirmationKind::Target(
                                    candidate.target.ok_or("Selection target missing")?,
                                ),
                                Instant::now(),
                            ));
                        } else {
                            publish(
                                &shared,
                                State::Armed,
                                "Waiting for a ready ability and hostile NPC in range",
                            );
                        }
                        return Ok(());
                    }
                    let Some(intent) = pending_intent(u, s, &consumed, Instant::now())? else {
                        publish(
                            &shared,
                            State::Armed,
                            "Waiting for ability readiness and target eligibility",
                        );
                        return Ok(());
                    };
                    if consumed
                        .get(&intent.rule_id)
                        .is_none_or(|seq| intent.sequence > *seq)
                    {
                        consumed.insert(intent.rule_id, intent.sequence); // Failed/unknown delivery is consumed too; never retry.
                        publish(
                            &shared,
                            State::Executing,
                            format!(
                                "Requesting original native {:?} events; cast outcome unknown",
                                intent.action.kind
                            ),
                        );
                        let authorization_epoch =
                            shared.authorization_epoch.load(Ordering::Acquire);
                        // Read the newest mailbox again immediately before dispatch.
                        if let Ok(m) = shared.mailbox.lock() {
                            if m.stop || m.shutdown {
                                return Err("Stop requested".into());
                            }
                            if let Some(newest) = &m.latest {
                                let latest_snapshot =
                                    newest.snapshot.as_ref().ok_or("Observation unavailable")?;
                                intent.validate(&newest.config, latest_snapshot, Instant::now())?;
                            }
                        } else {
                            return Err("Input mailbox fault".into());
                        }
                        if shared.experimental
                            && !matches!(intent.action.kind, ActionKind::Ability(2 | 3))
                        {
                            return Err("Experimental session allows only ability slots 2/3".into());
                        }
                        if shared.experimental {
                            spend_cast(&shared.casts_remaining)?;
                        }
                        native
                            .as_mut()
                            .ok_or("Native ability bridge unavailable")?
                            .cast(&u.config, intent, || {
                                if matches!(backend.hotkeys(), Ok((_, true)) | Err(_)) {
                                    emergency_stop();
                                    shared.stop.store(true, Ordering::Release);
                                }
                                shared.stop.load(Ordering::Acquire)
                                    || l.cancelled()
                                    || shared.authorization_epoch.load(Ordering::Acquire)
                                        != authorization_epoch
                                    || Instant::now() >= intent.expires_at
                                    || backend.validate(&s.binding).is_err()
                            })?;
                        let ActionKind::Ability(slot) = intent.action.kind else {
                            return Err("Only ability cooldown confirmation is supported".into());
                        };
                        pending = Some(Confirmation::new(
                            s,
                            ConfirmationKind::Cooldown(slot),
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
                pending_arm = None;
                pending = None;
                deliberate_request = false;
                armed = false;
                lease = None;
                native = None;
                publish(&shared, State::Blocked, e);
            }
        }
        let Ok(m) = shared.mailbox.lock() else {
            break;
        };
        let _ = shared.wake.wait_timeout(m, Duration::from_millis(10));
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
        let _ = shared.wake.wait_timeout(m, Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
        assert!(!pending.check(&update.config, &snapshot, fresh).unwrap());
        snapshot.sequence += 1;
        snapshot.capture_start = fresh;
        snapshot.capture_end = fresh;
        assert!(pending.check(&update.config, &snapshot, fresh).unwrap());
        snapshot.player.abilities[0]
            .cooldown_ms
            .as_mut()
            .unwrap()
            .value = 0;
        assert!(!pending.check(&update.config, &snapshot, fresh).unwrap());
        assert!(
            pending
                .check(&update.config, &snapshot, now + Duration::from_secs(2))
                .is_err()
        );
        snapshot.player.abilities[0].cooldown_ms = None;
        assert!(!pending.check(&update.config, &snapshot, fresh).unwrap());
        assert!(
            pending
                .check(&update.config, &snapshot, now + Duration::from_secs(2))
                .is_err()
        );
        snapshot.player.abilities[0].slot = 3;
        assert!(!pending.check(&update.config, &snapshot, fresh).unwrap());
        snapshot.player.abilities[0].slot = 2;
        snapshot
            .player
            .abilities
            .push(snapshot.player.abilities[0].clone());
        assert!(pending.check(&update.config, &snapshot, fresh).is_err());
    }
    #[test]
    fn target_confirmation_requires_fresh_exact_lifetime_and_never_accepts_a_different_target() {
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
        let mut snapshot = old.clone();
        let fresh = now + Duration::from_millis(1);
        snapshot.sequence += 1;
        snapshot.capture_start = fresh;
        snapshot.capture_end = fresh;
        assert!(!pending.check(&update.config, &snapshot, fresh).unwrap());
        snapshot.player.current_target = Some(Field {
            value: expected,
            observed_at: now,
        });
        assert!(pending.check(&update.config, &snapshot, fresh).is_err());
        snapshot.player.current_target.as_mut().unwrap().observed_at = fresh;
        assert!(pending.check(&update.config, &snapshot, fresh).unwrap());
        snapshot
            .player
            .current_target
            .as_mut()
            .unwrap()
            .value
            .lifetime += 1;
        assert!(pending.check(&update.config, &snapshot, fresh).is_err());
        snapshot.player.current_target = None;
        assert!(
            pending
                .check(&update.config, &snapshot, now + Duration::from_secs(2))
                .is_err()
        );
    }
    #[test]
    fn session_budget_is_consumed_before_attempt_and_arm_request_is_explicit_and_cleared_by_stop() {
        let _serial = LEASE_TEST.lock().unwrap();
        let shared = Arc::new(Shared {
            experimental: true,
            casts_remaining: AtomicU32::new(2),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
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
            let (deadline, generation) = mailbox.arm_request.unwrap();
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
        spend_cast(&shared.casts_remaining).unwrap();
        let update = arm_fixture(Instant::now());
        runtime.update(update.config.clone(), update.snapshot.clone(), None);
        let mut next = update.snapshot.unwrap();
        next.binding.session += 1;
        runtime.update(update.config, Some(next), None);
        assert_eq!(shared.casts_remaining.load(Ordering::Acquire), 1);
        spend_cast(&shared.casts_remaining).unwrap();
        assert!(spend_cast(&shared.casts_remaining).is_err());
        assert_eq!(shared.casts_remaining.load(Ordering::Acquire), 0);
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
    static LEASE_TEST: Mutex<()> = Mutex::new(());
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
            casts_remaining: AtomicU32::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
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
            casts_remaining: AtomicU32::new(0),
            authorization_epoch: std::sync::atomic::AtomicU64::new(0),
            mailbox: Mutex::new(Mailbox::default()),
            wake: Condvar::new(),
            stop: AtomicBool::new(false),
        };
        for n in 0..100 {
            publish(&shared, State::Blocked, n.to_string());
        }
        let m = shared.mailbox.lock().unwrap();
        assert_eq!(m.events.len(), 32);
        assert_eq!(m.status.reason, "99");
    }
}
