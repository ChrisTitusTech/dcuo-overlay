//! Combat observations and typed configuration. Arming is never persisted.
use crate::{
    combat::*,
    combat_input::{Runtime, State, Status},
};
use eframe::egui;
use std::time::{Duration, Instant};

pub struct CombatView {
    config: Config,
    runtime: Option<Runtime>,
    evaluator: Evaluator,
    execution_evaluator: Evaluator,
    execution_evaluation: Evaluation,
    execution_processed: Option<(Binding, u64)>,
    was_armed: bool,
    evaluation: Evaluation,
    allow_inputs: bool,
    inhibited: bool,
    save: Option<Config>,
    status: Status,
    only_nearby: bool,
    last_processed: Option<(Binding, u64)>,
    experimental: bool,
    experimental_start: Option<Instant>,
}
impl CombatView {
    pub fn new(config: Config, runtime_enabled: bool) -> Self {
        Self {
            config,
            runtime: runtime_enabled.then(Runtime::new),
            evaluator: Evaluator::default(),
            execution_evaluator: Evaluator::default(),
            execution_evaluation: Evaluation::default(),
            execution_processed: None,
            was_armed: false,
            evaluation: Evaluation::default(),
            allow_inputs: false,
            inhibited: false,
            save: None,
            status: Status::default(),
            only_nearby: true,
            last_processed: None,
            experimental: false,
            experimental_start: None,
        }
    }
    pub fn new_experimental(config: Config, runtime_enabled: bool) -> Self {
        let mut view = Self::new(config, false);
        view.runtime = runtime_enabled.then(|| Runtime::new_experimental(8));
        view.experimental = true;
        view
    }
    pub fn enable_experimental_session(&mut self) {
        if !self.experimental {
            return;
        }
        self.config.enabled = true;
        self.config.auto_target = true;
        self.config.intent_ttl_ms = 450;
        self.experimental_start = Some(Instant::now() + Duration::from_secs(30));
    }
    pub fn config(&self) -> &Config {
        &self.config
    }
    pub fn prepare_requested_abilities(&mut self) {
        self.stop();
        self.config.enabled = true;
        self.config.auto_target = true;
        if self.config.rules.is_empty() {
            self.config.rules = Config::ability_test().rules;
        }
        self.save = Some(self.config.clone());
    }
    pub fn status(&self) -> Status {
        self.status.clone()
    }
    pub fn take_save(&mut self) -> Option<Config> {
        self.save.take()
    }
    pub fn stop(&mut self) {
        self.experimental_start = None;
        self.allow_inputs = false;
        self.evaluator.reset();
        self.execution_evaluator.reset();
        self.execution_evaluation = Evaluation::default();
        self.execution_processed = None;
        self.was_armed = false;
        self.last_processed = None;
        self.evaluation = Evaluation::default();
        if let Some(runtime) = &self.runtime {
            runtime.stop();
        }
        self.status = Status {
            state: State::Stopped,
            reason: "Stopped; automatic inputs disabled".into(),
        };
    }
    fn evaluate_execution(&mut self, snapshot: Option<&Snapshot>, now: Instant, armed: bool) {
        if armed && !self.was_armed {
            self.execution_evaluator.reset();
            self.execution_processed = None;
            self.execution_evaluation = Evaluation::default();
        }
        self.was_armed = armed;
        if armed
            && self
                .runtime
                .as_ref()
                .is_some_and(|runtime| runtime.status().state == State::Executing)
        {
            self.execution_evaluation = Evaluation::default();
            return;
        }
        if armed && let Some(snapshot) = snapshot {
            let identity = (snapshot.binding.clone(), snapshot.sequence);
            let previous = self
                .execution_evaluation
                .intent
                .take()
                .filter(|intent| intent.validate(&self.config, snapshot, now).is_ok());
            if self.execution_processed.as_ref() != Some(&identity) {
                self.execution_evaluation =
                    self.execution_evaluator
                        .evaluate(&self.config, snapshot, now);
                self.execution_processed = Some(identity);
            }
            if self.execution_evaluation.intent.is_none() {
                self.execution_evaluation.intent = previous;
            }
        } else {
            self.execution_evaluation = Evaluation::default();
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context, snapshot: Option<&Snapshot>, inhibited: bool) {
        self.inhibited = inhibited;
        if let Some(deadline) = self.experimental_start {
            if Instant::now() >= deadline {
                self.experimental_start = None;
            } else if !inhibited
                && self.config.enabled
                && snapshot.is_some()
                && let Some(runtime) = &self.runtime
            {
                self.experimental_start = None;
                self.allow_inputs = true;
                runtime.request_arm();
            }
        }
        if inhibited || !self.config.enabled {
            if self.allow_inputs || self.evaluation.intent.is_some() {
                self.stop();
            }
            self.evaluator.reset();
            self.last_processed = None;
            self.evaluation = Evaluation::default();
            if let Some(runtime) = &self.runtime {
                let mut disabled = self.config.clone();
                disabled.enabled = false;
                runtime.update(disabled, None, None);
            }
            self.status = Status {
                state: State::Disarmed,
                reason: if inhibited {
                    "Combat requires a connected, unpaused game"
                } else {
                    "Combat observation is off"
                }
                .into(),
            };
            return;
        }
        let now = Instant::now();
        if let Some(snapshot) = snapshot {
            let previous = self
                .evaluation
                .intent
                .take()
                .filter(|intent| intent.validate(&self.config, snapshot, now).is_ok());
            let identity = (snapshot.binding.clone(), snapshot.sequence);
            if self.last_processed.as_ref() != Some(&identity) {
                let mut next = self.evaluator.evaluate(&self.config, snapshot, now);
                if next.intent.is_none() {
                    next.intent = previous;
                }
                self.evaluation = next;
                self.last_processed = Some(identity);
            } else {
                self.evaluation.intent = previous;
                if now >= snapshot.expires_at
                    || now.saturating_duration_since(snapshot.capture_start)
                        > Duration::from_millis(self.config.freshness_ms)
                {
                    self.evaluation.proximity.clear();
                    self.evaluation.suppressions = vec![Suppression {
                        rule_id: None,
                        reason: "Observation stale; waiting for a fresh capture".into(),
                    }];
                }
            }
        } else {
            // Missing data is not a proven reset of a consumed rule entry.
            self.evaluation = Evaluation {
                suppressions: vec![Suppression {
                    rule_id: None,
                    reason: "Waiting for combat observations".into(),
                }],
                ..Evaluation::default()
            };
        }
        let armed = self.allow_inputs
            && self.runtime.as_ref().is_some_and(|runtime| {
                matches!(runtime.status().state, State::Armed | State::Executing)
            });
        self.evaluate_execution(snapshot, now, armed);
        if let Some(runtime) = &self.runtime {
            let mut config = self.config.clone();
            if !self.allow_inputs {
                config.enabled = false;
            }
            runtime.update(
                config,
                snapshot.cloned(),
                if self.allow_inputs {
                    self.execution_evaluation.intent.clone()
                } else {
                    None
                },
            );
            self.status = runtime.status();
        } else {
            self.status = Status {
                state: State::Disarmed,
                reason: "Preview mode; input worker is disabled".into(),
            };
        }
        ctx.request_repaint_after(Duration::from_millis(50));
    }
    pub fn show(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        let before = self.config.clone();
        ui.heading("Combat");
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(
                &mut self.config.enabled,
                "Observe nearby NPCs and evaluate rules",
            );
            if ui.button("STOP combat").clicked() {
                self.stop();
            }
            ui.label(format!("{:?}: {}", self.status.state, self.status.reason));
        });
        ui.label("Distances are game units; world scale is unproven. Nearby NPCs are not proven hostile monsters.");
        ui.colored_label(egui::Color32::GOLD, if self.experimental {
            "Experimental native combat: at most 8 cast attempts this session. One action at a time; stop if release or cooldown cannot be confirmed. The general release-lifetime contract remains unproven."
        } else {
            "Native ability events replace desktop key broadcasts. Automatic casts are blocked until the ability event lifetime and release contract is validated. Observation and rule evaluation remain available."
        });
        let previous_allow = self.allow_inputs;
        ui.add_enabled(
            !self.inhibited
                && self.config.enabled
                && self.runtime.is_some()
                && (crate::native_game::PAIR_LIFETIME_PROVEN || self.experimental),
            egui::Checkbox::new(
                &mut self.allow_inputs,
                "Allow native combat actions for this session",
            ),
        );
        if previous_allow && !self.allow_inputs {
            self.stop();
        }
        ui.checkbox(
            &mut self.config.auto_target,
            "Select a hostile NPC in range when no target is selected",
        );
        if ui
            .add_enabled(
                self.allow_inputs,
                egui::Button::new("Arm native combat when game is focused"),
            )
            .clicked()
            && let Some(runtime) = &self.runtime
        {
            runtime.request_arm();
        }
        ui.label(if self.experimental {
            "Experimental permission applies only to this session. Ctrl+Shift+F8 requests foreground arming within the remaining budget; Ctrl+Shift+F9 stops. Editing a rule does not arm it."
        } else {
            "Permission starts off. Ctrl+Shift+F8 requests foreground arming when native activation is supported; Ctrl+Shift+F9 stops. Editing a rule does not arm it."
        });
        ui.horizontal(|ui| {
            ui.label("Display radius (game units)");
            ui.add(
                egui::DragValue::new(&mut self.config.display_radius)
                    .range(1.0..=1_000_000.0)
                    .speed(10.),
            );
            ui.checkbox(&mut self.only_nearby, "Within radius only");
        });
        self.roster(ui, snapshot);
        if let Some(snapshot) = snapshot {
            ui.label(&snapshot.player.ability_status);
            for ability in &snapshot.player.abilities {
                let now = Instant::now();
                let cooldown = ability
                    .cooldown_ms
                    .as_ref()
                    .filter(|field| fresh(field, snapshot, now, self.config.freshness_ms))
                    .map(|field| {
                        if field.value == 0 {
                            "ready".into()
                        } else {
                            format!("{:.1}s", f64::from(field.value) / 1000.0)
                        }
                    })
                    .unwrap_or("unknown".into());
                ui.label(format!(
                    "Key {} - {}: cooldown {}, resources {}",
                    ability.slot,
                    ability.name,
                    cooldown,
                    bool_text(
                        &ability.resources_ready,
                        snapshot,
                        now,
                        self.config.freshness_ms
                    )
                ));
            }
        }
        ui.separator();
        if let Some(intent) = &self.evaluation.intent {
            ui.label(format!(
                "Dry-run proposal: rule {} / {:?}; no game outcome is established",
                intent.rule_id, intent.action.kind
            ));
        } else {
            ui.label("Dry run: no eligible action");
        }
        egui::CollapsingHeader::new("Decision reasons")
            .default_open(true)
            .show(ui, |ui| {
                if self.evaluation.suppressions.is_empty() {
                    ui.label("Waiting for fresh observations or enabled rules.");
                }
                for reason in &self.evaluation.suppressions {
                    ui.label(format!(
                        "{}{}",
                        reason
                            .rule_id
                            .map(|id| format!("Rule {id}: "))
                            .unwrap_or_default(),
                        reason.reason
                    ));
                }
            });
        ui.separator();
        ui.heading("Rules");
        if ui
            .add_enabled(
                self.config.rules.len() <= MAX_RULES - 2,
                egui::Button::new("Add Birds' Blitz (2) / Gravity Well (3) cooldown rules"),
            )
            .clicked()
        {
            let next = self
                .config
                .rules
                .iter()
                .map(|r| r.id)
                .max()
                .unwrap_or(0)
                .saturating_add(1);
            for (id, slot, name) in [
                (next, 2, "Birds' Blitz"),
                (next.saturating_add(1), 3, "Gravity Well"),
            ] {
                let mut rule = example_rule(id, ActionKind::Ability(slot));
                rule.name = name.into();
                rule.action.keys = vec![slot.to_string()];
                rule.enter_range = 2400.0;
                rule.exit_range = 2450.0;
                rule.hard_range = 2400.0;
                rule.uncertainty = 25.0;
                rule.dwell_ms = 0;
                self.config.rules.push(rule);
            }
        }
        ui.label("New examples start disabled. A rule needs independent, fresh proof for every prerequisite; proximity alone cannot authorize input.");
        ui.horizontal_wrapped(|ui| {
            for (label, kind) in [
                ("Add attack", ActionKind::Attack),
                ("Add block", ActionKind::Block),
                ("Add dodge", ActionKind::Dodge),
                ("Add ability", ActionKind::Ability(1)),
            ] {
                if ui
                    .add_enabled(
                        self.config.rules.len() < MAX_RULES,
                        egui::Button::new(label),
                    )
                    .clicked()
                {
                    let next = (1..=u64::MAX)
                        .find(|id| !self.config.rules.iter().any(|rule| rule.id == *id))
                        .unwrap_or(1);
                    self.config.rules.push(example_rule(next, kind));
                }
            }
        });
        let mut remove = None;
        for (index, rule) in self.config.rules.iter_mut().enumerate() {
            egui::CollapsingHeader::new(format!(
                "{}: {}{}",
                rule.id,
                rule.name,
                if rule.enabled {
                    " (enabled)"
                } else {
                    " (disabled)"
                }
            ))
            .id_salt(("combat-rule", rule.id))
            .show(ui, |ui| {
                rule_editor(ui, rule);
                if ui.button("Remove rule").clicked() {
                    remove = Some(index);
                }
            });
        }
        if let Some(index) = remove {
            self.config.rules.remove(index);
        }
        egui::CollapsingHeader::new("Observation and intent deadlines").show(ui, |ui| {
            number(
                ui,
                "Maximum field age (ms)",
                &mut self.config.freshness_ms,
                1..=2000,
            );
            number(
                ui,
                "Maximum capture skew (ms)",
                &mut self.config.maximum_skew_ms,
                0..=2000,
            );
            number(
                ui,
                "Intent lifetime (ms)",
                &mut self.config.intent_ttl_ms,
                1..=2000,
            );
        });
        match self.config.validate() {
            Ok(()) => {
                ui.label(
                    "Configuration bounds valid. This does not validate game action contracts.",
                );
            }
            Err(reason) => {
                ui.colored_label(
                    egui::Color32::LIGHT_RED,
                    format!("Configuration rejected: {reason}"),
                );
            }
        }
        if before != self.config {
            self.config.version = self.config.version.saturating_add(1);
            self.stop();
            if self.config.validate().is_ok() {
                self.save = Some(self.config.clone());
            }
        }
    }
    fn roster(&self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        if self.inhibited {
            ui.label("Observations suspended.");
            return;
        }
        let Some(snapshot) = snapshot.filter(|_| self.config.enabled) else {
            ui.label("No combat observation available.");
            return;
        };
        let now = Instant::now();
        let age = now.saturating_duration_since(snapshot.capture_start);
        let stale =
            now >= snapshot.expires_at || age > Duration::from_millis(self.config.freshness_ms);
        ui.label(format!("Observation {}: {} ms old{}; {:?} coverage; {} candidate sightings (partial counts are lower bounds)",snapshot.sequence,age.as_millis(),if stale {" - STALE"} else {""},snapshot.coverage,snapshot.entities.len()));
        let target = snapshot
            .player
            .current_target
            .as_ref()
            .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
            .map(|f| f.value);
        ui.label(match target {
            Some(_) => "Current game target: observed (marked in the roster when present)",
            None => "Current game target: unknown",
        });
        let mut rows: Vec<_> = snapshot
            .entities
            .iter()
            .take(MAX_ENTITIES)
            .map(|entity| {
                (
                    entity,
                    display_distance(snapshot, entity, now, self.config.freshness_ms),
                )
            })
            .collect();
        rows.sort_by(|a, b| match (a.1, b.1) {
            (Some(a), Some(b)) => a.total_cmp(&b),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            _ => a.0.key.cmp(&b.0.key),
        });
        egui::ScrollArea::both().id_salt("combat-roster-scroll").max_height(260.).show(ui,|ui| {
            egui::Grid::new("combat-roster").striped(true).show(ui,|ui| {
                for label in ["NPC / entity","Classification","Distance (game units)","Hostile","Targetable","Alive","Health","Attacking","Age"] {ui.strong(label);}ui.end_row();
                let mut shown=0;
                for (entity,distance) in rows {
                    if self.only_nearby && distance.is_some_and(|d|d>self.config.display_radius) {continue;}
                    shown+=1;
                    let npc=entity.npc.as_ref().filter(|f|fresh(f,snapshot,now,self.config.freshness_ms)).map(|f|f.value);
                    let fallback=match npc {Some(true)=>"NPC candidate",Some(false)=>"Player candidate",None=>"Unknown entity"};
                    let name=entity.name.as_ref().filter(|f|fresh(f,snapshot,now,self.config.freshness_ms)).map(|f|f.value.as_str()).unwrap_or(fallback);
                    ui.label(format!("{}{}",if target==Some(entity.key) {"[target] "}else{""},name));
                    let class=entity.classification.as_ref().filter(|f|fresh(f,snapshot,now,self.config.freshness_ms)).map(|f|format!("{:?}",f.value)).unwrap_or_else(||if npc==Some(true) {"NPC; relationship unknown".into()}else{"Unknown".into()});
                    ui.label(class);
                    ui.label(distance.map(|d|format!("{d:.1}{}",if stale {" (stale)"} else {""})).unwrap_or_else(||"Unknown".into()));
                    ui.label(bool_text(&entity.hostile,snapshot,now,self.config.freshness_ms));
                    ui.label(bool_text(&entity.targetable,snapshot,now,self.config.freshness_ms));
                    ui.label(bool_text(&entity.alive,snapshot,now,self.config.freshness_ms));
                    ui.label(entity.health.as_ref().filter(|f|fresh(f,snapshot,now,self.config.freshness_ms)&&f.value.is_finite()&&(0.0..=1.0).contains(&f.value)).map(|f|format!("{:.0}%",f.value*100.)).unwrap_or_else(||"Unknown".into()));
                    ui.label(bool_text(&entity.attacking,snapshot,now,self.config.freshness_ms));
                    ui.label(entity.position.as_ref().map(|f|format!("{} ms{}",now.saturating_duration_since(f.observed_at).as_millis(),if fresh(f,snapshot,now,self.config.freshness_ms)&&!stale {""}else{" (stale)"})).unwrap_or_else(||"Unknown".into()));
                    ui.end_row();
                }
                if shown==0 {ui.label("No candidates in the selected proximity filter; incomplete coverage does not prove absence.");ui.end_row();}
            });
        });
    }
}
fn fresh<T>(f: &Field<T>, s: &Snapshot, now: Instant, age: u64) -> bool {
    f.observed_at >= s.capture_start
        && f.observed_at <= s.capture_end
        && s.capture_end <= now
        && now.saturating_duration_since(f.observed_at) <= Duration::from_millis(age)
}
fn bool_text(f: &Option<Field<bool>>, s: &Snapshot, now: Instant, age: u64) -> &'static str {
    match f.as_ref().filter(|f| fresh(f, s, now, age)) {
        Some(f) if f.value => "Yes",
        Some(_) => "No",
        None => "Unknown",
    }
}
fn display_distance(s: &Snapshot, e: &Entity, now: Instant, age: u64) -> Option<f64> {
    let p = s
        .player
        .position
        .as_ref()
        .filter(|f| fresh(f, s, now, age))?;
    let q = e.position.as_ref().filter(|f| fresh(f, s, now, age))?;
    if p.value.frame == 0
        || p.value.frame != q.value.frame
        || p.value.world != s.binding.world
        || q.value.world != s.binding.world
        || e.world != s.binding.world
    {
        return None;
    }
    let a = p.value.xyz;
    let b = q.value.xyz;
    if a.iter().chain(b.iter()).any(|v| !v.is_finite()) {
        return None;
    }
    let d = (a[0] - b[0]).hypot(a[1] - b[1]).hypot(a[2] - b[2]);
    d.is_finite().then_some(d)
}
fn example_rule(id: u64, kind: ActionKind) -> Rule {
    let (name, key, primitive, targeted, predicate) = match kind {
        ActionKind::Attack => (
            "Attack",
            "Mouse1",
            Primitive::Tap,
            true,
            Predicate::TargetHostile,
        ),
        ActionKind::Block => (
            "Block incoming cue",
            "Shift",
            Primitive::Hold,
            false,
            Predicate::Cue,
        ),
        ActionKind::Dodge => (
            "Dodge hazard cue",
            "Space",
            Primitive::Tap,
            false,
            Predicate::Cue,
        ),
        ActionKind::Ability(_) => (
            "Ability",
            "1",
            Primitive::Tap,
            true,
            Predicate::TargetHostile,
        ),
    };
    let duration_ms = if primitive == Primitive::Tap { 0 } else { 100 };
    Rule {
        id,
        name: name.into(),
        enabled: false,
        priority: 0,
        predicate,
        action: Action {
            kind,
            primitive,
            keys: vec![key.into()],
            duration_ms,
            contract_revision: 1,
            targeted,
        },
        trigger: Trigger::OncePerEntry,
        enter_range: 500.,
        exit_range: 550.,
        hard_range: 500.,
        uncertainty: 10.,
        dwell_ms: 100,
        minimum_interval_ms: 500,
    }
}
fn number(ui: &mut egui::Ui, label: &str, value: &mut u64, range: std::ops::RangeInclusive<u64>) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(egui::DragValue::new(value).range(range));
    });
}
fn radius(ui: &mut egui::Ui, label: &str, value: &mut f64) {
    ui.horizontal(|ui| {
        ui.label(label);
        ui.add(
            egui::DragValue::new(value)
                .range(0.0..=1_000_000.0)
                .speed(1.),
        );
    });
}
fn rule_editor(ui: &mut egui::Ui, r: &mut Rule) {
    ui.horizontal(|ui| {
        ui.checkbox(&mut r.enabled, "Enabled");
        ui.label("Name");
        ui.add(egui::TextEdit::singleline(&mut r.name).char_limit(80));
    });
    ui.horizontal(|ui| {
        ui.label("Priority");
        ui.add(egui::DragValue::new(&mut r.priority));
        ui.label("Defense always precedes offense");
    });
    egui::ComboBox::from_id_salt(("action", r.id))
        .selected_text(format!("{:?}", r.action.kind))
        .show_ui(ui, |ui| {
            for kind in [
                ActionKind::Attack,
                ActionKind::Block,
                ActionKind::Dodge,
                ActionKind::Ability(1),
            ] {
                ui.selectable_value(&mut r.action.kind, kind, format!("{kind:?}"));
            }
        });
    if let ActionKind::Ability(ref mut slot) = r.action.kind {
        ui.horizontal(|ui| {
            ui.label("Ability slot");
            ui.add(egui::DragValue::new(slot).range(1..=12));
        });
    }
    ui.checkbox(
        &mut r.action.targeted,
        "Requires the current proven hostile game target",
    );
    ui.label("Targetless actions require a separately proven targetless contract.");
    let mut predicate = match r.predicate {
        Predicate::TargetHostile => 0,
        Predicate::Cue => 1,
        Predicate::HealthBelow(_) => 2,
    };
    egui::ComboBox::from_id_salt(("predicate", r.id))
        .selected_text(
            [
                "Current hostile target",
                "Proven incoming/hazard cue",
                "Player health below",
            ][predicate],
        )
        .show_ui(ui, |ui| {
            for (i, label) in [
                "Current hostile target",
                "Proven incoming/hazard cue",
                "Player health below",
            ]
            .iter()
            .enumerate()
            {
                ui.selectable_value(&mut predicate, i, *label);
            }
        });
    r.predicate = match (predicate, &r.predicate) {
        (0, _) => Predicate::TargetHostile,
        (1, _) => Predicate::Cue,
        (2, Predicate::HealthBelow(v)) => Predicate::HealthBelow(*v),
        _ => Predicate::HealthBelow(0.3),
    };
    if let Predicate::HealthBelow(ref mut v) = r.predicate {
        ui.add(egui::Slider::new(v, 0.0..=1.0).text("Player health fraction"));
    }
    egui::ComboBox::from_id_salt(("primitive", r.id))
        .selected_text(format!("{:?}", r.action.primitive))
        .show_ui(ui, |ui| {
            for p in [Primitive::Tap, Primitive::Hold, Primitive::Chord] {
                let label = format!("{p:?}");
                ui.selectable_value(&mut r.action.primitive, p, label);
            }
        });
    let keys = if r.action.primitive == Primitive::Chord {
        2
    } else {
        1
    };
    r.action.keys.resize(keys, String::new());
    for (i, key) in r.action.keys.iter_mut().enumerate() {
        ui.horizontal(|ui| {
            ui.label(format!("Binding {}", i + 1));
            ui.add(egui::TextEdit::singleline(key).char_limit(16));
        });
    }
    ui.small("Keys: letters/digits, Mouse1, Mouse2, Space, Shift, Control, Alt, Up, Down, Left, Right. Bindings must match the game.");
    if r.action.primitive == Primitive::Tap {
        r.action.duration_ms = 0;
        ui.label("Instantaneous paired press/release; no timed hold.");
    } else {
        number(
            ui,
            "Maximum input duration (ms)",
            &mut r.action.duration_ms,
            1..=1000,
        );
    }
    number(
        ui,
        "Validated action contract revision",
        &mut r.action.contract_revision,
        1..=u64::MAX,
    );
    ui.small("The current native profile supports the exact slot 2/3 ability bindings only. Holds/chords and other actions remain unavailable.");
    radius(ui, "Enter radius (game units)", &mut r.enter_range);
    radius(ui, "Exit radius (game units)", &mut r.exit_range);
    radius(ui, "Hard action limit (game units)", &mut r.hard_range);
    radius(
        ui,
        "Position uncertainty margin (game units)",
        &mut r.uncertainty,
    );
    number(ui, "Entry dwell (ms)", &mut r.dwell_ms, 0..=60000);
    number(
        ui,
        "Minimum action interval (ms)",
        &mut r.minimum_interval_ms,
        50..=60000,
    );
    let mut repeat = matches!(r.trigger, Trigger::Repeat { .. });
    ui.checkbox(&mut repeat, "Bounded repeat while condition stays true");
    if repeat {
        if !matches!(r.trigger, Trigger::Repeat { .. }) {
            r.trigger = Trigger::Repeat { max_per_entry: 2 };
        }
        if let Trigger::Repeat {
            ref mut max_per_entry,
        } = r.trigger
        {
            ui.horizontal(|ui| {
                ui.label("Maximum actions per entry");
                ui.add(egui::DragValue::new(max_per_entry).range(1..=100));
            });
        }
    } else {
        r.trigger = Trigger::OncePerEntry;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn observation(now: Instant) -> Snapshot {
        let field = |value| {
            Some(Field {
                value,
                observed_at: now,
            })
        };
        Snapshot {
            binding: Binding {
                pawn: 0x10000,
                context_generation: 0,
                pid: 1,
                process_start: 1,
                build: "synthetic".into(),
                profile: "synthetic".into(),
                session: 1,
                world: 1,
                owner: 1,
            },
            sequence: 1,
            capture_start: now,
            capture_end: now,
            expires_at: now + Duration::from_millis(300),
            coverage: Coverage::Partial,
            player: Player {
                position: Some(Field {
                    value: Position {
                        xyz: [0., 0., 0.],
                        frame: 1,
                        world: 1,
                    },
                    observed_at: now,
                }),
                ..Player::default()
            },
            entities: vec![Entity {
                key: EntityKey {
                    object_index: 1,
                    object_id: 9,
                    lifetime: 1,
                },
                world: 1,
                name: Some(Field {
                    value: "Synthetic NPC".into(),
                    observed_at: now,
                }),
                npc: field(true),
                attacking: None,
                membership: field(true),
                classification: None,
                hostile: None,
                targetable: None,
                alive: field(true),
                health: None,
                position: Some(Field {
                    value: Position {
                        xyz: [300., 400., 0.],
                        frame: 1,
                        world: 1,
                    },
                    observed_at: now,
                }),
            }],
        }
    }
    #[test]
    fn roster_shows_unknown_relationship_without_promoting_npc_to_monster() {
        let now = Instant::now();
        let snapshot = observation(now);
        let config = Config {
            enabled: true,
            ..Config::default()
        };
        let mut view = CombatView::new(config, false);
        let ctx = egui::Context::default();
        view.poll(&ctx, Some(&snapshot), false);
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1600., 1200.),
                )),
                ..Default::default()
            },
            |ui| view.show(ui, Some(&snapshot)),
        );
        let text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::epaint::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        output.textures_delta.clear();
        assert!(text.contains("Synthetic NPC"));
        assert!(text.contains("relationship unknown"));
        assert!(text.contains("500.0"));
        assert!(text.contains("Current game target: unknown"));
        assert!(view.evaluation.intent.is_none());
        assert!(!view.allow_inputs);
        assert!(view.runtime.is_none());
        assert!(view.take_save().is_none());
    }
    #[test]
    fn distances_reject_stale_nonfinite_and_mixed_frames() {
        let now = Instant::now();
        let mut s = observation(now);
        assert_eq!(display_distance(&s, &s.entities[0], now, 300), Some(500.));
        assert!(display_distance(&s, &s.entities[0], now + Duration::from_secs(1), 300).is_none());
        s.entities[0].position.as_mut().unwrap().value.frame = 2;
        assert!(display_distance(&s, &s.entities[0], now, 300).is_none());
        s.entities[0].position.as_mut().unwrap().value.frame = 1;
        s.entities[0].position.as_mut().unwrap().value.xyz[0] = f64::NAN;
        assert!(display_distance(&s, &s.entities[0], now, 300).is_none());
    }
    #[test]
    fn inhibit_clears_intent_and_requires_new_transient_permission() {
        let snapshot = observation(Instant::now());
        let mut view = CombatView::new(
            Config {
                enabled: true,
                ..Config::default()
            },
            false,
        );
        view.allow_inputs = true;
        view.poll(&egui::Context::default(), Some(&snapshot), true);
        assert!(!view.allow_inputs);
        assert!(view.evaluation.intent.is_none());
        assert!(view.last_processed.is_none());
    }
    #[test]
    fn dry_run_consumption_does_not_exhaust_a_new_execution_arm_epoch() {
        let now = Instant::now();
        let mut snapshot = observation(now);
        let mut config = Config::ability_test();
        config.rules.truncate(1);
        let field = |value| {
            Some(Field {
                value,
                observed_at: now,
            })
        };
        let key = snapshot.entities[0].key;
        snapshot.player.gameplay = field(true);
        snapshot.player.alive = field(true);
        snapshot.player.owner = Some(Field {
            value: snapshot.binding.owner,
            observed_at: now,
        });
        snapshot.player.current_target = Some(Field {
            value: key,
            observed_at: now,
        });
        snapshot.entities[0].classification = Some(Field {
            value: Classification::Monster,
            observed_at: now,
        });
        snapshot.entities[0].hostile = field(true);
        snapshot.entities[0].targetable = field(true);
        snapshot.player.actions = vec![ActionEvidence {
            action: Some(config.rules[0].action.clone()),
            target: Some(key),
            kind: ActionKind::Ability(2),
            contract_revision: 1,
            ready: field(true),
            eligible: field(true),
            range: field(true),
            targetless: None,
            cue: None,
        }];
        let mut view = CombatView::new(config, false);
        assert!(
            view.evaluator
                .evaluate(&view.config, &snapshot, now)
                .intent
                .is_some()
        );
        let after_expiry = now + Duration::from_millis(150);
        view.evaluate_execution(Some(&snapshot), after_expiry, false);
        assert!(view.execution_evaluation.intent.is_none());
        snapshot.sequence += 1;
        view.evaluate_execution(Some(&snapshot), after_expiry, true);
        assert!(view.execution_evaluation.intent.is_some());
        view.evaluate_execution(Some(&snapshot), now + Duration::from_millis(300), true);
        assert!(view.execution_evaluation.intent.is_none());
    }
    #[test]
    fn examples_validate_and_start_disabled() {
        for kind in [
            ActionKind::Attack,
            ActionKind::Block,
            ActionKind::Dodge,
            ActionKind::Ability(1),
        ] {
            let rule = example_rule(1, kind);
            assert!(!rule.enabled);
            assert!(
                Config {
                    rules: vec![rule],
                    ..Config::default()
                }
                .validate()
                .is_ok()
            );
        }
    }
}
