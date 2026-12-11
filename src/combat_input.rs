//! Exclusive desktop ownership and a fail-closed combat execution worker.
//!
//! OS delivery is not game acceptance. Only bounded taps are implemented;
//! holds/chords remain blocked pending process-failure release evidence.
use crate::combat::{Action, ActionKind, Binding, Config, Intent, Primitive, Snapshot};
use std::{
    collections::{BTreeMap, VecDeque},
    sync::{
        Arc, Condvar, Mutex,
        atomic::{AtomicBool, AtomicU8, Ordering},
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
            reason: "Disarmed; Ctrl+Alt+F8 arms, Ctrl+Alt+F9 stops".into(),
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
    shutdown: bool,
    status: Status,
    events: VecDeque<Status>,
}
struct Shared {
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
        let shared = Arc::new(Shared {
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
        }
        self.shared.wake.notify_one();
    }
    pub fn stop(&self) {
        self.shared.stop.store(true, Ordering::Release);
        if let Ok(mut m) = self.shared.mailbox.lock() {
            m.stop = true;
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
            m.status = status.clone();
            if m.events.len() == 32 {
                m.events.pop_front();
            }
            m.events.push_back(status);
        }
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
    use crate::combat::{Classification, Predicate};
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
            || observed(&p.range, c, s, now).is_none()
        {
            continue;
        }
        if r.action.targeted {
            let Some(key) = observed(&s.player.current_target, c, s, now) else {
                continue;
            };
            if p.target.as_ref() != Some(key) {
                continue;
            }
            let mut entities = s.entities.iter().filter(|e| e.key == *key);
            let Some(e) = entities.next() else {
                continue;
            };
            if entities.next().is_some()
                || e.world != s.binding.world
                || e.key.object_id == 0
                || e.key.lifetime == 0
                || observed(&e.membership, c, s, now) != Some(&true)
                || observed(&e.classification, c, s, now) != Some(&Classification::Monster)
                || observed(&e.hostile, c, s, now) != Some(&true)
                || observed(&e.alive, c, s, now) != Some(&true)
                || observed(&e.targetable, c, s, now) != Some(&true)
            {
                continue;
            }
            let (Some(player), Some(target)) = (
                observed(&s.player.position, c, s, now),
                observed(&e.position, c, s, now),
            ) else {
                continue;
            };
            if player.frame == 0
                || player.frame != target.frame
                || player.world != s.binding.world
                || target.world != player.world
                || player.xyz.iter().chain(&target.xyz).any(|v| !v.is_finite())
            {
                continue;
            }
        } else if p.target.is_some() || observed(&p.targetless, c, s, now) != Some(&true) {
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
    loop {
        let (update, stop, shutdown) = match shared.mailbox.lock() {
            Ok(mut m) => {
                let u = m.latest.take();
                let s = m.stop;
                m.stop = false;
                (u, s, m.shutdown)
            }
            Err(_) => break,
        };
        if shutdown {
            break;
        }
        if stop {
            pending_arm = None;
            armed = false;
            lease = None;
            current = None;
            publish(
                &shared,
                State::Stopped,
                "Stopped; deliberate fresh arm required",
            );
        }
        if let Some(u) = update {
            let fingerprint = serde_json::to_string(&u.config).ok();
            let next_binding = u.snapshot.as_ref().map(|s| s.binding.clone());
            if config != fingerprint || binding != next_binding {
                pending_arm = None;
                armed = false;
                lease = None;
                consumed.clear();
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
        match backend.hotkeys() {
            Ok((_, true)) => {
                emergency_stop();
                shared.stop.store(true, Ordering::Release);
                pending_arm = None;
                armed = false;
                lease = None;
                current = None;
                publish(&shared, State::Stopped, "Emergency Stop");
            }
            Ok((true, false)) => {
                let focused = current
                    .as_ref()
                    .and_then(|u| u.snapshot.as_ref())
                    .ok_or_else(|| "Combat snapshot unavailable".to_string())
                    .and_then(|s| backend.validate(&s.binding));
                match focused {
                    Ok(()) => pending_arm = Some(Instant::now() + Duration::from_secs(2)),
                    Err(e) => {
                        pending_arm = None;
                        publish(&shared, State::Blocked, e);
                    }
                }
            }
            Err(e) => {
                pending_arm = None;
                armed = false;
                lease = None;
                publish(&shared, State::Blocked, e);
            }
            _ => {}
        }
        if let Some(deadline) = pending_arm {
            if Instant::now() >= deadline {
                pending_arm = None;
                publish(
                    &shared,
                    State::Blocked,
                    "Arm shortcut was not released within two seconds",
                );
            } else if backend.arm_released().unwrap_or(false) {
                pending_arm = None;
                let result = current
                    .as_ref()
                    .ok_or_else(|| "Combat snapshot unavailable".to_string())
                    .and_then(|u| {
                        let (s, action) = arm_eligible(u, Instant::now())?;
                        backend.validate(&s.binding)?;
                        backend.supported(action)?;
                        reserve(Owner::Combat)
                    });
                match result {
                    Ok(l) => {
                        lease = Some(l);
                        armed = true;
                        shared.stop.store(false, Ordering::Release);
                        publish(&shared, State::Armed, "Armed");
                    }
                    Err(e) => {
                        armed = false;
                        lease = None;
                        publish(&shared, State::Blocked, e);
                    }
                }
            }
        }
        if armed {
            let valid: Result<(), String> = current
                .as_ref()
                .ok_or_else(|| "Observation unavailable".into())
                .and_then(|u| {
                    let (s, _) = arm_eligible(u, Instant::now())?;
                    backend.validate(&s.binding)?;
                    let l = lease.as_ref().ok_or("Input lease missing")?;
                    if l.cancelled() || shared.stop.load(Ordering::Acquire) {
                        return Err("Stop requested".into());
                    }
                    let Some(intent) = u.intent.as_ref() else {
                        return Ok(());
                    };
                    intent.validate(&u.config, s, Instant::now())?;
                    primitive_valid(&intent.action)?;
                    if consumed
                        .get(&intent.rule_id)
                        .is_none_or(|seq| intent.sequence > *seq)
                    {
                        consumed.insert(intent.rule_id, intent.sequence); // Failed/unknown delivery is consumed too; never retry.
                        publish(
                            &shared,
                            State::Executing,
                            "Dispatching guarded tap; game outcome unknown",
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
                        crate::combat_dispatch::revalidate(&u.config, intent, || {
                            shared.stop.load(Ordering::Acquire)
                                || l.cancelled()
                                || shared.authorization_epoch.load(Ordering::Acquire)
                                    != authorization_epoch
                        })?;
                        backend.tap(&intent.action, &s.binding, || {
                            if shared.stop.load(Ordering::Acquire)
                                || l.cancelled()
                                || shared.authorization_epoch.load(Ordering::Acquire)
                                    != authorization_epoch
                                || Instant::now() >= intent.expires_at
                            {
                                Err("Dispatch cancelled, superseded or expired".into())
                            } else {
                                Ok(())
                            }
                        })?;
                        publish(
                            &shared,
                            State::Armed,
                            "OS delivered tap; game outcome unknown",
                        );
                    }
                    Ok(())
                });
            if let Err(e) = valid {
                armed = false;
                lease = None;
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
    static LEASE_TEST: Mutex<()> = Mutex::new(());
    #[test]
    fn latest_mailbox_stop_and_join_do_not_depend_on_reader_or_desktop() {
        let _serial = LEASE_TEST.lock().unwrap();
        let shared = Arc::new(Shared {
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
