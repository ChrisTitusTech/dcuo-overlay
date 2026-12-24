//! Pure, fail-closed combat observations and declarative dry-run evaluation.
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    time::{Duration, Instant},
};

pub const MAX_ENTITIES: usize = 512;
pub const MAX_RULES: usize = 32;
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Binding {
    pub pawn: u64,
    pub context_generation: u64,
    pub pid: u32,
    pub process_start: u64,
    pub build: String,
    pub profile: String,
    pub session: u64,
    pub world: u64,
    pub owner: u64,
}
#[derive(Clone, Debug)]
pub struct Field<T> {
    pub value: T,
    pub observed_at: Instant,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EntityKey {
    pub object_index: u32,
    pub object_id: u64,
    pub lifetime: u64,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Classification {
    Monster,
    Player,
    Pet,
    FriendlyNpc,
    NeutralNpc,
    Prop,
}
#[derive(Clone, Copy, Debug)]
pub struct Position {
    pub xyz: [f64; 3],
    pub frame: u64,
    pub world: u64,
}
#[derive(Clone, Debug)]
pub struct Entity {
    pub name: Option<Field<String>>,
    pub npc: Option<Field<bool>>,
    pub attacking: Option<Field<bool>>,
    pub key: EntityKey,
    pub world: u64,
    pub membership: Option<Field<bool>>,
    pub classification: Option<Field<Classification>>,
    pub hostile: Option<Field<bool>>,
    pub position: Option<Field<Position>>,
    pub targetable: Option<Field<bool>>,
    pub alive: Option<Field<bool>>,
    pub health: Option<Field<f64>>,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Coverage {
    Complete,
    Partial,
    Truncated,
    Unavailable,
}
#[derive(Clone, Debug, Default)]
pub struct Player {
    pub abilities: Vec<AbilityStatus>,
    pub ability_status: String,
    pub owner: Option<Field<u64>>,
    pub position: Option<Field<Position>>,
    pub alive: Option<Field<bool>>,
    pub gameplay: Option<Field<bool>>,
    pub current_target: Option<Field<EntityKey>>,
    /// Outer None is unknown; an observed None proves an empty selected-target slot.
    pub target_state: Option<Field<Option<EntityKey>>>,
    pub health: Option<Field<f64>>,
    pub actions: Vec<ActionEvidence>,
}
#[derive(Clone, Debug)]
pub struct AbilityStatus {
    pub slot: u8,
    pub name: String,
    pub cooldown_ms: Option<Field<u32>>,
    pub resources_ready: Option<Field<bool>>,
    pub range_units: Option<Field<f64>>,
}
#[derive(Clone, Debug)]
pub struct ActionEvidence {
    /// Validated exact binding/primitive/duration/target contract. Unknown blocks input.
    pub action: Option<Action>,
    /// Exact lifetime whose native eligibility/range was checked; None for targetless.
    pub target: Option<EntityKey>,
    pub kind: ActionKind,
    pub contract_revision: u64,
    pub ready: Option<Field<bool>>,
    pub eligible: Option<Field<bool>>,
    /// A proven native or independently validated action-specific range contract.
    pub range: Option<Field<bool>>,
    pub targetless: Option<Field<bool>>,
    pub cue: Option<Field<bool>>,
}
#[derive(Clone, Debug)]
pub struct Snapshot {
    pub binding: Binding,
    pub sequence: u64,
    pub capture_start: Instant,
    pub capture_end: Instant,
    pub expires_at: Instant,
    pub player: Player,
    pub entities: Vec<Entity>,
    pub coverage: Coverage,
}
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum ActionKind {
    Attack,
    Block,
    Dodge,
    Ability(u8),
}
impl ActionKind {
    fn defensive(self) -> bool {
        matches!(self, Self::Block | Self::Dodge)
    }
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub enum Primitive {
    Tap,
    Hold,
    Chord,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Action {
    pub kind: ActionKind,
    pub primitive: Primitive,
    pub keys: Vec<String>,
    pub duration_ms: u64,
    pub contract_revision: u64,
    pub targeted: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Predicate {
    TargetHostile,
    Cue,
    HealthBelow(f64),
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub enum Trigger {
    OncePerEntry,
    Repeat { max_per_entry: u32 },
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Rule {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub priority: i32,
    pub predicate: Predicate,
    pub action: Action,
    pub trigger: Trigger,
    pub enter_range: f64,
    pub exit_range: f64,
    pub hard_range: f64,
    pub uncertainty: f64,
    pub dwell_ms: u64,
    pub minimum_interval_ms: u64,
}
fn default_max_vertical_delta() -> Option<f64> {
    Some(350.0)
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub version: u64,
    pub enabled: bool,
    pub auto_target: bool,
    pub display_radius: f64,
    #[serde(default = "default_max_vertical_delta")]
    pub max_vertical_delta: Option<f64>,
    pub freshness_ms: u64,
    pub maximum_skew_ms: u64,
    pub intent_ttl_ms: u64,
    pub rules: Vec<Rule>,
}
impl Default for Config {
    fn default() -> Self {
        Self {
            version: 1,
            enabled: false,
            auto_target: false,
            display_radius: 5000.,
            max_vertical_delta: default_max_vertical_delta(),
            freshness_ms: 500,
            maximum_skew_ms: 200,
            intent_ttl_ms: 100,
            rules: vec![],
        }
    }
}
impl Config {
    // Disabled slots must not enlarge the active scan. Keep the range control
    // available when both slots are disabled so they can be configured again.
    pub fn auto_combat_range(&self) -> Option<f64> {
        let slots = self
            .rules
            .iter()
            .filter(|r| matches!(r.action.kind, ActionKind::Ability(2 | 3)));
        let enabled = slots.clone().any(|r| r.enabled);
        slots
            .filter(|r| !enabled || r.enabled)
            .map(|r| r.hard_range.min(r.enter_range))
            .reduce(f64::max)
    }

    pub fn roster_radius(&self) -> f64 {
        self.auto_combat_range().unwrap_or(self.display_radius)
    }

    pub fn ability_test() -> Self {
        let mut config = Self {
            enabled: true,
            auto_target: true,
            max_vertical_delta: Some(350.0),
            ..Default::default()
        };
        for (id, slot, name) in [(1, 2, "Birds' Blitz"), (2, 3, "Gravity Well")] {
            config.rules.push(Rule {
                id,
                name: name.into(),
                enabled: true,
                priority: 0,
                predicate: Predicate::TargetHostile,
                action: Action {
                    kind: ActionKind::Ability(slot),
                    primitive: Primitive::Tap,
                    keys: vec![slot.to_string()],
                    duration_ms: 0,
                    contract_revision: 1,
                    targeted: true,
                },
                trigger: Trigger::OncePerEntry,
                enter_range: 1500.0,
                exit_range: 1550.0,
                hard_range: 1500.0,
                uncertainty: 25.0,
                dwell_ms: 0,
                minimum_interval_ms: 500,
            });
        }
        config
    }
    pub fn validate(&self) -> Result<(), String> {
        if self.version == 0
            || !self.display_radius.is_finite()
            || self.display_radius <= 0.
            || self
                .max_vertical_delta
                .is_some_and(|dz| !dz.is_finite() || !(10.0..=50_000.0).contains(&dz))
            || self.rules.len() > MAX_RULES
            || !(1..=2000).contains(&self.freshness_ms)
            || self.maximum_skew_ms > self.freshness_ms
            || self.intent_ttl_ms == 0
            || self.intent_ttl_ms > self.freshness_ms
        {
            return Err("invalid configuration bounds".into());
        }
        let mut ids = std::collections::BTreeSet::new();
        for r in &self.rules {
            if !ids.insert(r.id)
                || r.id == 0
                || r.name.len() > 80
                || r.action.contract_revision == 0
                || [r.enter_range, r.exit_range, r.hard_range, r.uncertainty]
                    .iter()
                    .any(|v| !v.is_finite() || *v < 0.)
                || r.enter_range > r.exit_range
                || r.enter_range > r.hard_range
                || r.hard_range == 0.
                || r.dwell_ms > 60000
                || !(50..=60000).contains(&r.minimum_interval_ms)
                || (r.action.primitive == Primitive::Tap && r.action.duration_ms != 0)
                || (r.action.primitive != Primitive::Tap
                    && !(1..=1000).contains(&r.action.duration_ms))
                || r.action.keys.is_empty()
                || r.action.keys.len() > 2
                || r.action.keys.iter().any(|k| !valid_key(k))
                || (r.action.keys.len() == 2 && r.action.keys[0] == r.action.keys[1])
                || (r.action.primitive != Primitive::Chord && r.action.keys.len() != 1)
                || (r.action.primitive == Primitive::Chord
                    && (r.action.kind != ActionKind::Dodge || r.action.keys.len() != 2))
                || matches!(r.action.kind, ActionKind::Ability(slot) if slot == 0 || slot > 12)
                || matches!(r.trigger, Trigger::Repeat { max_per_entry } if max_per_entry == 0 || max_per_entry > 100)
                || matches!(r.predicate, Predicate::HealthBelow(v) if !v.is_finite() || !(0.0..=1.0).contains(&v))
            {
                return Err(format!("invalid rule {}", r.id));
            }
        }
        Ok(())
    }
}
fn valid_key(k: &str) -> bool {
    (k.len() == 1 && k.bytes().all(|b| b.is_ascii_alphanumeric()))
        || matches!(
            k,
            "Space"
                | "Shift"
                | "Control"
                | "Alt"
                | "Mouse1"
                | "Mouse2"
                | "Up"
                | "Down"
                | "Left"
                | "Right"
        )
}
#[derive(Clone, Debug)]
pub struct Intent {
    pub rule_id: u64,
    pub config_version: u64,
    pub config_signature: String,
    pub binding: Binding,
    pub sequence: u64,
    pub expires_at: Instant,
    pub action: Action,
    pub target: Option<EntityKey>,
}
#[derive(Clone, Debug)]
pub struct Suppression {
    pub rule_id: Option<u64>,
    pub reason: String,
}
#[derive(Clone, Debug)]
pub struct Proximity {
    pub key: EntityKey,
    pub distance: Option<f64>,
    pub within: Option<bool>,
}
#[derive(Clone, Debug, Default)]
pub struct Evaluation {
    pub intent: Option<Intent>,
    pub suppressions: Vec<Suppression>,
    pub proximity: Vec<Proximity>,
}
#[derive(Default)]
struct RuleState {
    entry: Option<Instant>,
    last: Option<Instant>,
    count: u32,
    target: Option<EntityKey>,
}
#[derive(Default)]
pub struct Evaluator {
    binding: Option<Binding>,
    config: Option<Config>,
    last_clock: Option<Instant>,
    clock_fault: bool,
    last_sequence: Option<u64>,
    states: BTreeMap<u64, RuleState>,
}
impl Evaluator {
    pub fn reset(&mut self) {
        *self = Self::default();
    }
    /// Clears only `rule_id`'s repetition/interval history so a skipped
    /// pre-dispatch intent can replan on the next fresh snapshot without
    /// resetting unrelated rules.
    pub fn replan_rule(&mut self, rule_id: u64) {
        self.states.remove(&rule_id);
    }
    pub fn evaluate(&mut self, config: &Config, snapshot: &Snapshot, now: Instant) -> Evaluation {
        let mut out = Evaluation::default();
        if self.clock_fault || self.last_clock.is_some_and(|last| now < last) {
            self.clock_fault = true;
            suppress(&mut out, None, "clock moved backwards");
            return out;
        }
        // Configuration content changes reset entry state even if a caller forgot to bump version.
        if self.binding.as_ref() != Some(&snapshot.binding)
            || self.config.as_ref().is_none_or(|old| {
                serde_json::to_string(old).ok() != serde_json::to_string(config).ok()
            })
        {
            self.states.clear();
            self.last_sequence = None;
            self.binding = Some(snapshot.binding.clone());
            self.config = Some(config.clone());
        }
        self.last_clock = Some(now);
        if let Err(reason) = base_valid(config, snapshot, now) {
            for state in self.states.values_mut() {
                state.entry = None;
            }
            suppress(&mut out, None, reason);
            return out;
        }
        let radius = config.roster_radius();
        for entity in &snapshot.entities {
            let distance = distance(config, snapshot, entity, now).ok();
            out.proximity.push(Proximity {
                key: entity.key,
                distance,
                within: distance.map(|d| d <= radius),
            });
        }
        if self
            .last_sequence
            .is_some_and(|seq| snapshot.sequence <= seq)
        {
            suppress(
                &mut out,
                None,
                "observation already evaluated or sequence regressed",
            );
            return out;
        }
        self.last_sequence = Some(snapshot.sequence);
        let mut rules: Vec<_> = config.rules.iter().filter(|r| r.enabled).collect();
        rules.sort_by_key(|r| {
            (
                !r.action.kind.defensive(),
                std::cmp::Reverse(r.priority),
                r.id,
            )
        });
        for rule in rules {
            let state = self.states.entry(rule.id).or_default();
            let previous_target = state.target;
            let result = dependencies(
                config,
                snapshot,
                rule,
                now,
                state.entry.is_some()
                    && snapshot.player.current_target.as_ref().map(|f| f.value) == state.target,
            );
            let target = match result {
                Ok(target) => target,
                Err(reason) => {
                    state.entry = None;
                    // Only a proven predicate/range exit rearms an entry. Unknown
                    // observations cannot turn an already consumed entry into a new one.
                    if matches!(
                        reason.as_str(),
                        "predicate false"
                            | "action range not satisfied"
                            | "health predicate false"
                            | "action not ready"
                    ) {
                        state.count = 0;
                    }
                    suppress(&mut out, Some(rule.id), reason);
                    continue;
                }
            };
            if previous_target != target {
                let last = state.last;
                *state = RuleState {
                    last,
                    ..RuleState::default()
                };
            }
            state.target = target;
            let entry = *state.entry.get_or_insert(now);
            let max = match rule.trigger {
                Trigger::OncePerEntry => 1,
                Trigger::Repeat { max_per_entry } => max_per_entry,
            };
            let reason = if now.duration_since(entry) < Duration::from_millis(rule.dwell_ms) {
                Some("entry dwell pending")
            } else if state.count >= max {
                Some("entry repetition limit reached")
            } else if state.last.is_some_and(|last| {
                now.duration_since(last) < Duration::from_millis(rule.minimum_interval_ms)
            }) {
                Some("minimum interval pending")
            } else if out.intent.is_some() {
                Some("higher priority action selected")
            } else {
                None
            };
            if let Some(reason) = reason {
                suppress(&mut out, Some(rule.id), reason);
                continue;
            }
            state.last = Some(now);
            state.count += 1;
            out.intent = Some(Intent {
                rule_id: rule.id,
                config_version: config.version,
                config_signature: serde_json::to_string(config).expect("validated finite config"),
                binding: snapshot.binding.clone(),
                sequence: snapshot.sequence,
                expires_at: snapshot
                    .expires_at
                    .min(now + Duration::from_millis(config.intent_ttl_ms))
                    .min(snapshot.capture_start + Duration::from_millis(config.freshness_ms)),
                action: rule.action.clone(),
                target,
            });
        }
        out
    }
}
fn suppress(out: &mut Evaluation, rule_id: Option<u64>, reason: impl Into<String>) {
    out.suppressions.push(Suppression {
        rule_id,
        reason: reason.into(),
    });
}
pub(crate) fn base_valid(c: &Config, s: &Snapshot, now: Instant) -> Result<(), String> {
    c.validate()?;
    if !c.enabled {
        return Err("combat disabled".into());
    }
    if s.binding.pid == 0
        || s.binding.process_start == 0
        || s.binding.build.is_empty()
        || s.binding.profile.is_empty()
        || s.binding.session == 0
        || s.binding.world == 0
        || s.binding.owner == 0
        || s.entities.len() > MAX_ENTITIES
        || s.player.actions.len() > MAX_RULES
        || s.capture_start > s.capture_end
        || s.capture_end > now
        || now >= s.expires_at
        || now.duration_since(s.capture_start) > Duration::from_millis(c.freshness_ms)
        || s.capture_end.duration_since(s.capture_start) > Duration::from_millis(c.maximum_skew_ms)
    {
        return Err("invalid, mixed, oversized or stale snapshot".into());
    }
    let mut keys = std::collections::BTreeSet::new();
    if s.entities
        .iter()
        .any(|e| e.key.object_id == 0 || e.key.lifetime == 0 || !keys.insert(e.key))
    {
        return Err("ambiguous entity lifetime".into());
    }
    Ok(())
}
pub(crate) fn field<'a, T>(
    c: &Config,
    s: &Snapshot,
    f: &'a Option<Field<T>>,
    now: Instant,
) -> Result<&'a T, String> {
    let f = f.as_ref().ok_or("required field unknown")?;
    if f.observed_at > s.capture_end
        || f.observed_at < s.capture_start
        || now.duration_since(f.observed_at) > Duration::from_millis(c.freshness_ms)
    {
        return Err("required field stale or incoherent".into());
    }
    Ok(&f.value)
}
fn yes(c: &Config, s: &Snapshot, f: &Option<Field<bool>>, now: Instant) -> Result<(), String> {
    if *field(c, s, f, now)? {
        Ok(())
    } else {
        Err("required condition false".into())
    }
}
fn distance(c: &Config, s: &Snapshot, e: &Entity, now: Instant) -> Result<f64, String> {
    let p = field(c, s, &s.player.position, now)?;
    let q = field(c, s, &e.position, now)?;
    if p.frame == 0
        || p.frame != q.frame
        || p.world != s.binding.world
        || q.world != p.world
        || e.world != p.world
        || p.xyz.iter().chain(q.xyz.iter()).any(|v| !v.is_finite())
    {
        return Err("incompatible position frame".into());
    }
    let d = (p.xyz[0] - q.xyz[0])
        .hypot(p.xyz[1] - q.xyz[1])
        .hypot(p.xyz[2] - q.xyz[2]);
    if d.is_finite() {
        Ok(d)
    } else {
        Err("distance overflow".into())
    }
}
fn dependencies(
    c: &Config,
    s: &Snapshot,
    r: &Rule,
    now: Instant,
    latched: bool,
) -> Result<Option<EntityKey>, String> {
    if *field(c, s, &s.player.owner, now)? != s.binding.owner {
        return Err("owner mismatch".into());
    }
    yes(c, s, &s.player.alive, now)?;
    yes(c, s, &s.player.gameplay, now)?;
    let mut proofs =
        s.player.actions.iter().filter(|a| {
            a.kind == r.action.kind && a.contract_revision == r.action.contract_revision
        });
    let proof = proofs.next().ok_or("action contract unavailable")?;
    if proof.action.as_ref() != Some(&r.action) {
        return Err("action binding contract unknown or changed".into());
    }
    if proofs.next().is_some() {
        return Err("ambiguous action contract".into());
    }
    if !*field(c, s, &proof.ready, now)? {
        return Err("action not ready".into());
    }
    yes(c, s, &proof.eligible, now)?;
    if !*field(c, s, &proof.range, now)? {
        return Err("action range not satisfied".into());
    }
    let target = if r.action.targeted {
        let key = *field(c, s, &s.player.current_target, now)?;
        if proof.target != Some(key) {
            return Err("action proof target mismatch".into());
        }
        let e = s
            .entities
            .iter()
            .find(|e| e.key == key)
            .ok_or("current target lifetime unavailable")?;
        if e.world != s.binding.world {
            return Err("target world mismatch".into());
        }
        yes(c, s, &e.membership, now)?;
        if *field(c, s, &e.classification, now)? != Classification::Monster {
            return Err("target is not a proven monster".into());
        }
        yes(c, s, &e.hostile, now)?;
        yes(c, s, &e.alive, now)?;
        yes(c, s, &e.targetable, now)?;
        let d = distance(c, s, e, now)? + r.uncertainty;
        if !d.is_finite()
            || d > r.hard_range
            || d > if latched { r.exit_range } else { r.enter_range }
        {
            return Err("action range not satisfied".into());
        }
        if let Some(max_dz) = c.max_vertical_delta {
            let p = field(c, s, &s.player.position, now)?;
            let ep = field(c, s, &e.position, now)?;
            let dz = (p.xyz[2] - ep.xyz[2]).abs();
            if !dz.is_finite() || dz > max_dz {
                return Err("target vertical height exceeds limit".into());
            }
        }
        Some(key)
    } else {
        yes(c, s, &proof.targetless, now)?;
        if proof.target.is_some() {
            return Err("targetless proof carries target".into());
        }
        None
    };
    match r.predicate {
        Predicate::TargetHostile if target.is_none() => {
            return Err("target predicate requires current target".into());
        }
        Predicate::Cue if !*field(c, s, &proof.cue, now)? => {
            return Err("predicate false".into());
        }
        Predicate::HealthBelow(threshold) => {
            let health = *field(c, s, &s.player.health, now)?;
            if !health.is_finite() || !(0.0..=1.0).contains(&health) {
                return Err("health invalid".into());
            }
            if health >= threshold {
                return Err("health predicate false".into());
            }
        }
        _ => {}
    }
    Ok(target)
}
impl Intent {
    /// Revalidate every dependency against a fresh snapshot immediately before dispatch.
    pub fn validate(&self, c: &Config, s: &Snapshot, now: Instant) -> Result<(), String> {
        base_valid(c, s, now)?;
        if now >= self.expires_at
            || self.binding != s.binding
            || self.config_version != c.version
            || serde_json::to_string(c).ok().as_ref() != Some(&self.config_signature)
            || s.sequence < self.sequence
        {
            return Err("intent expired or superseded".into());
        }
        let r = c
            .rules
            .iter()
            .find(|r| r.id == self.rule_id && r.enabled)
            .ok_or("rule disabled or removed")?;
        if r.action != self.action || dependencies(c, s, r, now, true)? != self.target {
            return Err("intent dependencies changed".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replan_rule_preserves_unrelated_rule_history() {
        let now = Instant::now();
        let (mut config, mut snapshot) = fixture(now);
        config.rules[0].priority = 100;
        config.rules[0].trigger = Trigger::OncePerEntry;
        let mut second = config.rules[0].clone();
        second.id = 2;
        second.action.kind = ActionKind::Ability(3);
        second.action.keys = vec!["3".into()];
        second.priority = 50;
        config.rules.push(second);
        snapshot.player.actions[0].action = Some(config.rules[0].action.clone());
        let mut action_b = snapshot.player.actions[0].clone();
        action_b.kind = ActionKind::Ability(3);
        action_b.action = Some(config.rules[1].action.clone());
        snapshot.player.actions.push(action_b);
        let mut evaluator = Evaluator::default();
        // Both rules emit once (order follows priority).
        let first = evaluator.evaluate(&config, &snapshot, now);
        let first_id = first.intent.as_ref().map(|i| i.rule_id).unwrap();
        snapshot.sequence += 1;
        let second = evaluator.evaluate(&config, &snapshot, now + Duration::from_millis(10));
        let second_id = second.intent.as_ref().map(|i| i.rule_id).unwrap();
        assert_ne!(first_id, second_id);
        // Neither rule fires again before replan.
        snapshot.sequence += 1;
        assert!(
            evaluator
                .evaluate(&config, &snapshot, now + Duration::from_millis(20))
                .intent
                .is_none()
        );
        // Replanning only the second rule lets only it emit again; the first stays consumed.
        evaluator.replan_rule(second_id);
        snapshot.sequence += 1;
        let replanned = evaluator.evaluate(&config, &snapshot, now + Duration::from_millis(30));
        assert_eq!(
            replanned.intent.as_ref().map(|i| i.rule_id),
            Some(second_id)
        );
    }

    #[test]
    fn roster_tracks_active_slots_instead_of_saved_display_radius() {
        let mut config = Config::ability_test();
        config.display_radius = 5000.;
        assert_eq!(config.roster_radius(), 1500.);
        config.rules[0].enter_range = 600.;
        config.rules[1].enter_range = 900.;
        assert_eq!(config.roster_radius(), 900.);
        config.rules[1].enabled = false;
        assert_eq!(config.roster_radius(), 600.);
        config.rules.clear();
        assert_eq!(config.roster_radius(), 5000.);
    }

    fn f<T>(value: T, now: Instant) -> Option<Field<T>> {
        Some(Field {
            value,
            observed_at: now,
        })
    }
    fn fixture(now: Instant) -> (Config, Snapshot) {
        let key = EntityKey {
            object_index: 1,
            object_id: 1,
            lifetime: 1,
        };
        let action = Action {
            kind: ActionKind::Attack,
            primitive: Primitive::Tap,
            keys: vec!["1".into()],
            duration_ms: 0,
            contract_revision: 1,
            targeted: true,
        };
        let rule = Rule {
            id: 1,
            name: "attack".into(),
            enabled: true,
            priority: 0,
            predicate: Predicate::TargetHostile,
            action,
            trigger: Trigger::OncePerEntry,
            enter_range: 5.,
            exit_range: 6.,
            hard_range: 5.5,
            uncertainty: 0.1,
            dwell_ms: 0,
            minimum_interval_ms: 100,
        };
        let c = Config {
            enabled: true,
            rules: vec![rule],
            ..Config::default()
        };
        let s = Snapshot {
            binding: Binding {
                pawn: 0x10000,
                context_generation: 0,
                pid: 1,
                process_start: 1,
                build: "test".into(),
                profile: "test".into(),
                session: 1,
                world: 1,
                owner: 1,
            },
            sequence: 1,
            capture_start: now,
            capture_end: now,
            expires_at: now + Duration::from_secs(1),
            coverage: Coverage::Partial,
            player: Player {
                abilities: Vec::new(),
                ability_status: String::new(),
                owner: f(1, now),
                position: f(
                    Position {
                        xyz: [0., 0., 0.],
                        frame: 1,
                        world: 1,
                    },
                    now,
                ),
                alive: f(true, now),
                gameplay: f(true, now),
                current_target: f(key, now),
                target_state: f(Some(key), now),
                health: None,
                actions: vec![ActionEvidence {
                    action: Some(c.rules[0].action.clone()),
                    target: Some(key),
                    kind: ActionKind::Attack,
                    contract_revision: 1,
                    ready: f(true, now),
                    eligible: f(true, now),
                    range: f(true, now),
                    targetless: None,
                    cue: None,
                }],
            },
            entities: vec![Entity {
                name: None,
                npc: None,
                attacking: None,
                key,
                world: 1,
                membership: f(true, now),
                classification: f(Classification::Monster, now),
                hostile: f(true, now),
                position: f(
                    Position {
                        xyz: [3., 0., 0.],
                        frame: 1,
                        world: 1,
                    },
                    now,
                ),
                targetable: f(true, now),
                alive: f(true, now),
                health: None,
            }],
        };
        (c, s)
    }
    #[test]
    fn valid_partial_individual_and_revalidation() {
        let now = Instant::now();
        let (c, mut s) = fixture(now);
        let mut e = Evaluator::default();
        let intent = e.evaluate(&c, &s, now).intent.unwrap();
        assert!(intent.validate(&c, &s, now).is_ok());
        s.player.actions[0].ready = None;
        assert!(intent.validate(&c, &s, now).is_err());
    }
    #[test]
    fn missing_proofs_never_authorize() {
        let now = Instant::now();
        let (c, s) = fixture(now);
        for i in 0..8 {
            let mut s = s.clone();
            match i {
                0 => s.player.gameplay = None,
                1 => s.entities[0].hostile = None,
                2 => s.entities[0].membership = None,
                3 => s.player.actions[0].range = None,
                4 => s.player.actions[0].ready = None,
                5 => s.entities[0].alive = None,
                6 => s.entities[0].targetable = None,
                _ => s.player.current_target = None,
            };
            assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
        }
    }
    #[test]
    fn proximity_does_not_establish_action_range() {
        let now = Instant::now();
        let (c, mut s) = fixture(now);
        s.player.actions[0].range = None;
        let out = Evaluator::default().evaluate(&c, &s, now);
        assert_eq!(out.proximity[0].within, Some(true));
        assert!(out.intent.is_none());
    }
    #[test]
    fn stale_and_mixed_generation_and_target_reuse_rejected() {
        let now = Instant::now();
        let (c, mut s) = fixture(now);
        let intent = Evaluator::default().evaluate(&c, &s, now).intent.unwrap();
        assert!(
            intent
                .validate(&c, &s, now + Duration::from_secs(1))
                .is_err()
        );
        s.binding.world += 1;
        assert!(intent.validate(&c, &s, now).is_err());
        s.binding.world -= 1;
        s.entities[0].key.lifetime += 1;
        assert!(intent.validate(&c, &s, now).is_err());
    }
    #[test]
    fn unknown_does_not_rearm_and_repeated_sequence_does_not_repeat() {
        let now = Instant::now();
        let (c, mut s) = fixture(now);
        let mut e = Evaluator::default();
        assert!(e.evaluate(&c, &s, now).intent.is_some());
        assert!(e.evaluate(&c, &s, now).intent.is_none());
        s.sequence += 1;
        s.player.actions[0].ready = None;
        assert!(e.evaluate(&c, &s, now).intent.is_none());
        s.sequence += 1;
        s.player.actions[0].ready = f(true, now);
        assert!(e.evaluate(&c, &s, now).intent.is_none());
    }
    #[test]
    fn proven_cooldown_exit_rearms_the_next_ready_cycle() {
        let now = Instant::now();
        let (mut c, mut s) = fixture(now);
        c.rules[0].minimum_interval_ms = 50;
        let mut evaluator = Evaluator::default();
        assert!(evaluator.evaluate(&c, &s, now).intent.is_some());
        s.sequence += 1;
        s.player.actions[0].ready = f(false, now);
        assert!(evaluator.evaluate(&c, &s, now).intent.is_none());
        s.sequence += 1;
        s.player.actions[0].ready = f(true, now);
        assert!(
            evaluator
                .evaluate(&c, &s, now + Duration::from_millis(51))
                .intent
                .is_some()
        );
    }
    #[test]
    fn ability_autofire_waits_arbitrates_and_requires_proven_new_ready_cycles() {
        let now = Instant::now();
        let (_, mut snapshot) = fixture(now);
        let mut config = Config::ability_test();
        for rule in &mut config.rules {
            rule.minimum_interval_ms = 50;
        }
        let target = snapshot.player.current_target.clone();
        let proof = snapshot.player.actions[0].clone();
        snapshot.player.actions = config
            .rules
            .iter()
            .map(|rule| ActionEvidence {
                action: Some(rule.action.clone()),
                kind: rule.action.kind,
                ..proof.clone()
            })
            .collect();
        let mut evaluator = Evaluator::default();
        let mut next = |snapshot: &mut Snapshot, elapsed_ms| {
            snapshot.sequence += 1;
            evaluator.evaluate(&config, snapshot, now + Duration::from_millis(elapsed_ms))
        };

        // Ready abilities wait for a current target instead of consuming their entries.
        snapshot.player.current_target = None;
        assert!(next(&mut snapshot, 0).intent.is_none());
        snapshot.player.current_target = target.clone();
        for action in &mut snapshot.player.actions {
            action.ready = f(false, now);
        }
        assert!(next(&mut snapshot, 1).intent.is_none());
        for action in &mut snapshot.player.actions {
            action.ready = f(true, now);
        }
        assert_eq!(
            next(&mut snapshot, 2).intent.unwrap().action.kind,
            ActionKind::Ability(2)
        );

        // Arbitration does not consume Gravity Well while Birds' Blitz wins.
        snapshot.player.actions[0].ready = None;
        assert_eq!(
            next(&mut snapshot, 3).intent.unwrap().action.kind,
            ActionKind::Ability(3)
        );
        snapshot.player.actions[0].ready = f(true, now);
        snapshot.player.current_target = None;
        assert!(next(&mut snapshot, 60).intent.is_none());
        snapshot.player.current_target = target;
        assert!(next(&mut snapshot, 61).intent.is_none());

        // Neither a lost target nor unknown readiness permits unconfirmed retry spam.
        for action in &mut snapshot.player.actions {
            action.ready = None;
        }
        assert!(next(&mut snapshot, 62).intent.is_none());
        for action in &mut snapshot.player.actions {
            action.ready = f(true, now);
        }
        assert!(next(&mut snapshot, 63).intent.is_none());

        // Each slot rearms independently only after an observed not-ready cycle.
        for (index, slot, elapsed) in [(1, 3, 64), (0, 2, 66)] {
            snapshot.player.actions[index].ready = f(false, now);
            assert!(next(&mut snapshot, elapsed).intent.is_none());
            snapshot.player.actions[index].ready = f(true, now);
            assert_eq!(
                next(&mut snapshot, elapsed + 1).intent.unwrap().action.kind,
                ActionKind::Ability(slot)
            );
        }
        assert!(next(&mut snapshot, 120).intent.is_none());
    }
    #[test]
    fn native_range_exit_rearms_but_unknown_range_does_not() {
        let now = Instant::now();
        for range in [None, f(false, now)] {
            let (mut c, mut s) = fixture(now);
            c.rules[0].minimum_interval_ms = 50;
            let mut evaluator = Evaluator::default();
            assert!(evaluator.evaluate(&c, &s, now).intent.is_some());
            s.sequence += 1;
            s.player.actions[0].range = range.clone();
            assert!(evaluator.evaluate(&c, &s, now).intent.is_none());
            s.sequence += 1;
            s.player.actions[0].range = f(true, now);
            assert_eq!(
                evaluator
                    .evaluate(&c, &s, now + Duration::from_millis(51))
                    .intent
                    .is_some(),
                range.is_some()
            );
        }
    }
    #[test]
    fn defensive_priority_and_single_pending() {
        let now = Instant::now();
        let (mut c, mut s) = fixture(now);
        let mut defense = c.rules[0].clone();
        defense.id = 2;
        defense.priority = -100;
        defense.action.kind = ActionKind::Block;
        defense.action.targeted = false;
        defense.predicate = Predicate::Cue;
        let mut proof = s.player.actions[0].clone();
        proof.kind = ActionKind::Block;
        proof.action = Some(defense.action.clone());
        proof.target = None;
        proof.targetless = f(true, now);
        proof.cue = f(true, now);
        s.player.actions.push(proof);
        c.rules.push(defense);
        assert_eq!(
            Evaluator::default()
                .evaluate(&c, &s, now)
                .intent
                .unwrap()
                .rule_id,
            2
        );
    }
    #[test]
    fn hard_limit_overrides_exit_hysteresis() {
        let now = Instant::now();
        let (mut c, mut s) = fixture(now);
        c.rules[0].trigger = Trigger::Repeat { max_per_entry: 3 };
        let mut e = Evaluator::default();
        let intent = e.evaluate(&c, &s, now).intent.unwrap();
        s.entities[0].position.as_mut().unwrap().value.xyz[0] = 5.5;
        assert!(intent.validate(&c, &s, now).is_err());
        s.sequence += 1;
        assert!(e.evaluate(&c, &s, now).intent.is_none());
    }
    #[test]
    fn bounds_and_nonfinite_config_rejected() {
        let now = Instant::now();
        let (mut c, _) = fixture(now);
        c.rules[0].hard_range = f64::NAN;
        assert!(c.validate().is_err());
        c.rules[0].hard_range = 5.;
        c.rules[0].action.keys = vec!["Exec(cmd)".into()];
        assert!(c.validate().is_err());
    }
    #[test]
    fn future_field_and_invalid_coordinates_suppress() {
        let now = Instant::now();
        let (c, mut s) = fixture(now);
        s.player.alive.as_mut().unwrap().observed_at = now + Duration::from_millis(1);
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
        s.player.alive = f(true, now);
        s.entities[0].position.as_mut().unwrap().value.xyz[0] = f64::INFINITY;
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
    }
    #[test]
    fn dwell_repetition_and_clock_fault_are_bounded() {
        let now = Instant::now();
        let (mut c, mut s) = fixture(now);
        c.rules[0].dwell_ms = 20;
        c.rules[0].trigger = Trigger::Repeat { max_per_entry: 2 };
        let mut e = Evaluator::default();
        assert!(e.evaluate(&c, &s, now).intent.is_none());
        s.sequence += 1;
        assert!(
            e.evaluate(&c, &s, now + Duration::from_millis(20))
                .intent
                .is_some()
        );
        s.sequence += 1;
        assert!(
            e.evaluate(&c, &s, now + Duration::from_millis(30))
                .intent
                .is_none()
        );
        s.sequence += 1;
        assert!(
            e.evaluate(&c, &s, now + Duration::from_millis(120))
                .intent
                .is_some()
        );
        s.sequence += 1;
        assert!(
            e.evaluate(&c, &s, now + Duration::from_millis(220))
                .intent
                .is_none()
        );
        assert!(e.evaluate(&c, &s, now).intent.is_none());
        s.sequence += 1;
        assert!(
            e.evaluate(&c, &s, now + Duration::from_millis(230))
                .intent
                .is_none()
        );
    }
    #[test]
    fn config_edit_and_cross_target_action_proof_invalidate() {
        let now = Instant::now();
        let (mut c, mut s) = fixture(now);
        let intent = Evaluator::default().evaluate(&c, &s, now).intent.unwrap();
        c.rules[0].dwell_ms = 100;
        assert!(intent.validate(&c, &s, now).is_err());
        c.rules[0].dwell_ms = 0;
        s.entities[0].key.lifetime += 1;
        s.player.current_target = f(s.entities[0].key, now);
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
    }
    #[test]
    fn key_and_primitive_changes_require_new_independent_proof() {
        let now = Instant::now();
        let (mut c, mut s) = fixture(now);
        c.rules[0].action.keys = vec!["2".into()];
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
        s.player.actions[0].action = Some(c.rules[0].action.clone());
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_some());
        c.rules[0].action.primitive = Primitive::Hold;
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
        c.rules[0].action.primitive = Primitive::Tap;
        s.player.actions[0].action = None;
        assert!(Evaluator::default().evaluate(&c, &s, now).intent.is_none());
    }
    #[test]
    fn defaults_are_disabled_and_serializable() {
        let c = Config::default();
        assert!(!c.enabled);
        assert!(c.rules.is_empty());
        assert!(c.validate().is_ok());
        assert!(serde_json::from_str::<Config>("{}").is_ok());
    }
}
