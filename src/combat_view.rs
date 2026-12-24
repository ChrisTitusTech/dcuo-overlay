//! Combat observations and typed configuration. Arming is never persisted.
use crate::{
    combat::*,
    combat_input::{Runtime, State, Status},
};
use eframe::egui;
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq)]
struct RuntimeUpdateKey {
    config_version: u64,
    effective_enabled: bool,
    snapshot_sequence: Option<u64>,
    allow_inputs: bool,
    intent: Option<(u64, u64)>,
}

pub struct CombatView {
    config: Config,
    runtime: Option<Runtime>,
    runtime_enabled: bool,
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
    only_monsters: bool,
    last_processed: Option<(Binding, u64)>,
    experimental: bool,
    experimental_start: Option<Instant>,
    requested_on: bool,
    noncombat_requested: bool,
    request_generation: u64,
    resume_at: Option<Instant>,
    recovery_capture_after: Option<Instant>,
    recovery_sequence: Option<(Binding, u64)>,
    last_runtime_update: Option<RuntimeUpdateKey>,
    patrol_points: [Option<crate::combat_input::CampAnchor>; 2],
    saved_patrols: Vec<crate::settings::SavedPatrol>,
    save_patrols: Option<Vec<crate::settings::SavedPatrol>>,
    patrol_name: String,
    patrol_area: String,
}
impl CombatView {
    pub fn new(mut config: Config, runtime_enabled: bool) -> Self {
        if config.rules.is_empty() {
            config.auto_target = true;
        }
        for rule in config
            .rules
            .iter_mut()
            .filter(|r| matches!(r.action.kind, ActionKind::Ability(2 | 3)))
        {
            if rule.enter_range > 1500.0 {
                rule.enter_range = 1500.0;
            }
            if rule.hard_range > 1500.0 {
                rule.hard_range = 1500.0;
            }
            if rule.exit_range > 1550.0 {
                rule.exit_range = 1550.0;
            }
        }
        Self {
            config,
            runtime: runtime_enabled.then(Runtime::new),
            runtime_enabled,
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
            only_monsters: false,
            last_processed: None,
            experimental: false,
            experimental_start: None,
            requested_on: false,
            noncombat_requested: false,
            request_generation: crate::combat_input::cancellation_generation(),
            resume_at: None,
            recovery_capture_after: None,
            recovery_sequence: None,
            last_runtime_update: None,
            patrol_points: [None, None],
            saved_patrols: Vec::new(),
            save_patrols: None,
            patrol_name: String::new(),
            patrol_area: String::new(),
        }
    }
    pub fn new_experimental(config: Config, runtime_enabled: bool) -> Self {
        let mut view = Self::new(config, false);
        view.runtime = runtime_enabled.then(Runtime::new_experimental);
        view.runtime_enabled = runtime_enabled;
        view.experimental = true;
        view.only_monsters = true;
        view
    }
    pub(crate) fn enable_anti_away(&mut self) {
        if !self.runtime_enabled || self.requested_on || self.noncombat_requested {
            return;
        }
        if !self.experimental {
            self.runtime = None;
            self.runtime = Some(Runtime::new_experimental());
            self.experimental = true;
        }
        self.noncombat_requested = true;
        self.request_generation = crate::combat_input::cancellation_generation();
        self.last_runtime_update = None;
        let now = Instant::now();
        self.resume_at = Some(now);
        self.recovery_capture_after = Some(now);
        self.status = Status {
            state: State::CoolingDown,
            reason: "Anti-away waiting for fresh gameplay".into(),
        };
    }
    // Only the explicit resume control can reset a fault in activity-only mode.
    fn resume_anti_away(&mut self) {
        if !self.input_requested() && self.runtime_enabled {
            if let Some(runtime) = &self.runtime {
                runtime.reset_fault();
            }
            self.enable_anti_away();
        }
    }
    fn combat_off(&mut self) {
        let generation = self.request_generation;
        if generation == crate::combat_input::cancellation_generation() {
            self.pause_execution();
            self.enable_anti_away();
            self.request_generation = generation;
        } else {
            self.stop();
        }
    }
    pub(crate) fn needs_observation(&self) -> bool {
        self.config.enabled || self.noncombat_requested
    }
    fn input_requested(&self) -> bool {
        self.requested_on || self.noncombat_requested
    }
    fn activity_label(&self) -> &'static str {
        if self.noncombat_requested && self.runtime.as_ref().and_then(Runtime::camp).is_none() {
            "Anti-away only"
        } else if self.input_requested() {
            "Anti-away on"
        } else {
            "Anti-away off"
        }
    }
    pub fn enable_experimental_session(&mut self) {
        self.prepare_experimental_configuration();
        match self.begin_experimental_session() {
            Ok(()) => {}
            Err(reason) => {
                self.status = Status {
                    state: State::Blocked,
                    reason,
                }
            }
        }
    }
    fn load_ability_preset(&mut self) {
        self.config.rules = Config::ability_test().rules;
    }
    fn prepare_experimental_configuration(&mut self) {
        if self.config.rules.is_empty() {
            self.load_ability_preset();
        }
        self.config.enabled = true;
        self.config.intent_ttl_ms = 450.min(self.config.freshness_ms);
    }
    fn begin_experimental_session(&mut self) -> Result<(), String> {
        if !self.runtime_enabled {
            return Err("Connect to the game before starting combat".into());
        }
        experimental_rules_ready(&self.config)?;
        let previous = self.last_processed.clone();
        if self.input_requested() || self.allow_inputs {
            self.pause_execution();
        }
        if !self.experimental {
            // Retain one executor for the application's experimental session;
            // Explicit Stop revokes intent; temporary guards use this same executor.
            self.runtime = None;
            self.runtime = Some(Runtime::new_experimental());
            self.experimental = true;
        }
        if let Some(runtime) = &self.runtime {
            runtime.reset_fault();
        }
        self.requested_on = true;
        self.request_generation = crate::combat_input::cancellation_generation();
        self.allow_inputs = false;
        self.resume_at = None;
        self.recovery_capture_after = Some(Instant::now());
        self.recovery_sequence = previous;
        self.experimental_start = Some(Instant::now() + Duration::from_secs(30));
        self.status = Status {
            state: State::Disarmed,
            reason: "Waiting for fresh gameplay; temporary guards keep the toggle on".into(),
        };
        Ok(())
    }
    pub(crate) fn automatic_combat_on(&self) -> bool {
        self.requested_on
    }
    pub fn replace_config(&mut self, config: Config) {
        self.stop();
        self.config = config;
        self.save = None;
    }
    fn finish_configuration(&mut self, before: Config, start: bool) {
        if start {
            self.prepare_experimental_configuration();
        }
        if before != self.config {
            self.config.version = self.config.version.saturating_add(1);
            if self.requested_on && !self.config.enabled {
                self.combat_off();
            } else if self.input_requested() {
                self.suspend_execution();
            } else {
                self.stop();
            }
            if self.config.validate().is_ok() {
                self.save = Some(self.config.clone());
            }
        }
        if start && let Err(reason) = self.begin_experimental_session() {
            self.status = Status {
                state: State::Blocked,
                reason,
            };
        }
    }
    pub fn config(&self) -> &Config {
        &self.config
    }
    pub fn only_monsters(&self) -> bool {
        self.only_monsters
    }
    pub fn set_only_monsters(&mut self, enabled: bool) {
        self.only_monsters = enabled;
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
    pub fn set_saved_patrols(&mut self, patrols: Vec<crate::settings::SavedPatrol>) {
        self.saved_patrols = patrols;
    }
    pub fn take_saved_patrols(&mut self) -> Option<Vec<crate::settings::SavedPatrol>> {
        self.save_patrols.take()
    }
    pub fn set_patrol_area(&mut self, area: Option<&str>) {
        self.patrol_area = area.unwrap_or_default().to_owned();
    }
    pub fn stop(&mut self) {
        if let Some(runtime) = &self.runtime {
            runtime.set_camp(None);
            runtime.set_patrol(None);
        }
        self.stop_execution();
    }
    // Changing Auto Combat replaces the helper but retains the user's camp.
    fn pause_execution(&mut self) {
        self.reset_execution(false);
    }
    fn stop_execution(&mut self) {
        self.reset_execution(true);
    }
    fn reset_execution(&mut self, stop_runtime: bool) {
        self.noncombat_requested = false;
        self.requested_on = false;
        self.experimental_start = None;
        self.resume_at = None;
        self.recovery_capture_after = None;
        self.recovery_sequence = None;
        self.allow_inputs = false;
        self.last_runtime_update = None;
        self.evaluator.reset();
        self.execution_evaluator.reset();
        self.execution_evaluation = Evaluation::default();
        self.execution_processed = None;
        self.was_armed = false;
        self.last_processed = None;
        self.evaluation = Evaluation::default();
        if let Some(runtime) = &self.runtime {
            if stop_runtime {
                runtime.stop();
            } else {
                runtime.pause();
            }
        }
        self.status = if stop_runtime {
            Status {
                state: State::Stopped,
                reason: "Stopped; automatic inputs disabled".into(),
            }
        } else {
            Status {
                state: State::CoolingDown,
                reason: "Switching mode; waiting for fresh gameplay".into(),
            }
        };
    }
    fn suspend_execution(&mut self) {
        if self.allow_inputs || self.experimental_start.is_some() || self.resume_at.is_none() {
            let now = Instant::now();
            self.recovery_capture_after = Some(now);
            self.recovery_sequence = self.last_processed.clone();
            let camp_only =
                self.noncombat_requested && self.runtime.as_ref().and_then(Runtime::camp).is_some();
            let delay = if camp_only {
                crate::combat_input::CAMP_RETRY
            } else {
                Duration::from_secs(1)
            };
            self.resume_at = Some(now + delay);
            self.experimental_start = None;
            self.allow_inputs = false;
            self.execution_evaluator.reset();
            self.execution_evaluation = Evaluation::default();
            self.execution_processed = None;
            self.was_armed = false;
            if let Some(runtime) = &self.runtime {
                runtime.pause();
            }
        }
    }
    fn fresh_for_resume(&self, snapshot: &Snapshot, now: Instant) -> bool {
        snapshot.capture_start <= snapshot.capture_end
            && snapshot.capture_end <= now
            && now < snapshot.expires_at
            && now.duration_since(snapshot.capture_start)
                <= Duration::from_millis(self.config.freshness_ms)
            && self
                .recovery_capture_after
                .is_none_or(|after| snapshot.capture_start > after)
            && self
                .recovery_sequence
                .as_ref()
                .is_none_or(|(binding, sequence)| {
                    binding != &snapshot.binding || snapshot.sequence > *sequence
                })
    }
    fn evaluate_execution(&mut self, snapshot: Option<&Snapshot>, now: Instant, armed: bool) {
        let replan_rules = self
            .runtime
            .as_ref()
            .map(Runtime::take_replan_rules)
            .unwrap_or_default();
        if armed && !self.was_armed {
            self.execution_evaluator.reset();
            self.execution_processed = None;
            self.execution_evaluation = Evaluation::default();
        } else if !replan_rules.is_empty() {
            for rule_id in &replan_rules {
                self.execution_evaluator.replan_rule(*rule_id);
            }
            if self
                .execution_evaluation
                .intent
                .as_ref()
                .is_some_and(|intent| replan_rules.contains(&intent.rule_id))
            {
                self.execution_evaluation.intent = None;
            }
            self.last_runtime_update = None;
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
    fn publish_disabled(&mut self) {
        let key = RuntimeUpdateKey {
            config_version: self.config.version,
            effective_enabled: false,
            snapshot_sequence: None,
            allow_inputs: false,
            intent: None,
        };
        if self.last_runtime_update != Some(key)
            && let Some(runtime) = &self.runtime
        {
            let mut disabled = self.config.clone();
            disabled.enabled = false;
            runtime.update(disabled, None, None);
            self.last_runtime_update = Some(key);
        }
    }
    pub fn poll(&mut self, ctx: &egui::Context, snapshot: Option<&Snapshot>, inhibited: bool) {
        self.inhibited = inhibited;
        if let Some(anchor) = self.runtime.as_ref().and_then(Runtime::camp)
            && snapshot.is_some_and(|s| anchor.binding != s.binding)
        {
            self.change_camp(None);
        }
        if let Some(s) = snapshot {
            if self
                .patrol_points
                .iter()
                .flatten()
                .any(|p| p.binding != s.binding)
            {
                self.patrol_points = [None, None];
            }
            if let Some(route) = self.runtime.as_ref().and_then(Runtime::patrol)
                && route.binding != s.binding
            {
                self.change_patrol(None);
            }
        }
        if self.input_requested()
            && self.request_generation != crate::combat_input::cancellation_generation()
        {
            self.stop();
        }
        if self.input_requested()
            && let Some(fault) = self.runtime.as_ref().and_then(Runtime::fault)
        {
            self.suspend_execution();
            self.publish_disabled();
            self.status = fault;
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        }
        let now = Instant::now();
        if self.input_requested()
            && self.allow_inputs
            && self
                .runtime
                .as_ref()
                .is_some_and(|r| r.status().state == State::CoolingDown)
        {
            self.suspend_execution();
        }
        if self
            .experimental_start
            .is_some_and(|deadline| now >= deadline)
        {
            self.suspend_execution();
        }
        if inhibited || !self.needs_observation() {
            if self.input_requested() {
                self.suspend_execution();
            } else if self.allow_inputs || self.experimental_start.is_some() {
                self.stop();
            }
            self.evaluator.reset();
            self.last_processed = None;
            self.evaluation = Evaluation::default();
            self.publish_disabled();
            self.status = self
                .runtime
                .as_ref()
                .and_then(Runtime::fault)
                .filter(|_| self.input_requested())
                .unwrap_or(Status {
                    state: if self.input_requested() {
                        State::CoolingDown
                    } else {
                        State::Disarmed
                    },
                    reason: if inhibited {
                        "Waiting for a connected, unpaused game"
                    } else {
                        "Combat observation is off"
                    }
                    .into(),
                });
            ctx.request_repaint_after(Duration::from_millis(150));
            return;
        }
        let mut arm_deadline = None;
        if self.input_requested()
            && !self.allow_inputs
            && snapshot.is_some_and(|s| self.fresh_for_resume(s, now))
        {
            if self.experimental_start.is_none() && self.resume_at.is_some_and(|at| now >= at) {
                self.experimental_start = Some(now + Duration::from_secs(30));
                self.resume_at = None;
            }
            arm_deadline = self.experimental_start;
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
        let armed = self.requested_on
            && self.allow_inputs
            && self.runtime.as_ref().is_some_and(|runtime| {
                matches!(runtime.status().state, State::Armed | State::Executing)
            });
        self.evaluate_execution(snapshot, now, armed);
        if let Some(runtime) = &self.runtime {
            let effective_enabled =
                self.needs_observation() && (self.allow_inputs || arm_deadline.is_some());
            if let Some(deadline) = arm_deadline {
                let mut config = self.config.clone();
                config.enabled = effective_enabled;
                self.last_runtime_update = None;
                let accepted = if self.noncombat_requested {
                    runtime.activity_update(
                        config,
                        snapshot.cloned(),
                        Some((deadline, self.request_generation)),
                    )
                } else {
                    runtime.arm_at_generation(
                        config,
                        snapshot.cloned(),
                        deadline,
                        self.request_generation,
                    )
                };
                if accepted {
                    self.allow_inputs = true;
                    self.experimental_start = None;
                    self.resume_at = None;
                }
            } else {
                let intent_key = if self.allow_inputs {
                    self.execution_evaluation
                        .intent
                        .as_ref()
                        .map(|intent| (intent.rule_id, intent.sequence))
                } else {
                    None
                };
                let update_key = RuntimeUpdateKey {
                    config_version: self.config.version,
                    effective_enabled,
                    snapshot_sequence: snapshot.map(|s| s.sequence),
                    allow_inputs: self.allow_inputs,
                    intent: intent_key,
                };
                if self.last_runtime_update != Some(update_key) {
                    let mut config = self.config.clone();
                    config.enabled = effective_enabled;
                    if self.noncombat_requested {
                        runtime.activity_update(config, snapshot.cloned(), None);
                    } else {
                        runtime.update(
                            config,
                            snapshot.cloned(),
                            if self.allow_inputs {
                                self.execution_evaluation.intent.clone()
                            } else {
                                None
                            },
                        );
                    }
                    self.last_runtime_update = Some(update_key);
                }
            }
            self.status = runtime
                .fault()
                .filter(|_| self.input_requested())
                .unwrap_or_else(|| runtime.status());
            if self.input_requested()
                && (self.status.state == State::Disarmed
                    || (!self.allow_inputs && self.status.state != State::Blocked))
            {
                self.status.state = State::CoolingDown;
            }
        } else {
            self.status = Status {
                state: State::Disarmed,
                reason: "Preview mode; input worker is disabled".into(),
            };
        }
        if self.input_requested()
            || self.allow_inputs
            || matches!(self.status.state, State::Executing | State::Armed)
        {
            ctx.request_repaint_after(Duration::from_millis(80));
        } else if self.config.enabled && !self.inhibited && snapshot.is_some() {
            ctx.request_repaint_after(Duration::from_millis(150));
        }
    }
    fn slot_readiness(&self, snapshot: Option<&Snapshot>, slot: u8) -> (String, String, f32, bool) {
        let fallback_name = match slot {
            2 => "Birds' Blitz",
            3 => "Gravity Well",
            _ => "Ability",
        };
        let rule_name = self
            .config
            .rules
            .iter()
            .find(|r| r.action.kind == ActionKind::Ability(slot))
            .map(|r| r.name.as_str())
            .unwrap_or(fallback_name);
        let Some(snapshot) = snapshot else {
            return (rule_name.into(), "--".into(), 0.0, false);
        };
        let Some(ability) = snapshot.player.abilities.iter().find(|a| a.slot == slot) else {
            return (rule_name.into(), "--".into(), 0.0, false);
        };
        let now = Instant::now();
        let res_ok = ability
            .resources_ready
            .as_ref()
            .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
            .map(|f| f.value);
        match ability
            .cooldown_ms
            .as_ref()
            .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
        {
            Some(field) if field.value == 0 => {
                let text = if res_ok == Some(false) {
                    "Low pwr".into()
                } else {
                    "Ready".into()
                };
                (ability.name.clone(), text, 1.0, res_ok != Some(false))
            }
            Some(field) => {
                let secs = f64::from(field.value) / 1000.0;
                // Visual bar scaled against a 12s window so short cooldowns animate smoothly.
                let frac = (1.0 - (secs as f32 / 12.0)).clamp(0.08, 0.95);
                (ability.name.clone(), format!("{secs:.1}s"), frac, false)
            }
            None => (ability.name.clone(), "?".into(), 0.0, false),
        }
    }

    pub fn dock_ui(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        let p = crate::theme::Palette::of(ui);
        let before = self.config.clone();
        let ready = self.config.rules.is_empty() || experimental_rules_ready(&self.config).is_ok();
        let mut enabled = self.automatic_combat_on();
        let mut start_requested = false;

        crate::theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                crate::theme::section_title(ui, "Auto Combat");
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let can_toggle = enabled || (self.runtime_enabled && ready);
                    let resp = crate::theme::toggle_switch(ui, &mut enabled, can_toggle)
                        .on_hover_text(
                            "Session-only native combat (Ctrl+Shift+F9 stops immediately).",
                        );
                    if resp.changed() {
                        if enabled {
                            start_requested = true;
                        } else {
                            self.combat_off();
                        }
                    }
                });
            });

            self.camp_toggle(ui, snapshot);
            self.patrol_controls(ui, snapshot);
            let (state_fg, state_bg) = match self.status.state {
                State::Armed | State::Executing => (p.green, p.green_bg),
                State::Blocked => (p.amber, p.amber_bg),
                _ => (p.muted, p.track_bg),
            };
            ui.horizontal(|ui| {
                crate::theme::pill(ui, &format!("{:?}", self.status.state), state_fg, state_bg)
                    .on_hover_text(&self.status.reason);
                ui.small(self.activity_label());
                if self.input_requested() && self.inhibited {
                    ui.label(egui::RichText::new("Paused").size(10.0).color(p.amber))
                        .on_hover_text("Waiting for connected, unpaused game.");
                }
            });

            ui.add_space(3.0);
            for slot in [2u8, 3u8] {
                let (name, cd_text, frac, is_ready) = self.slot_readiness(snapshot, slot);
                let color = if is_ready {
                    p.green
                } else if frac > 0.0 {
                    p.amber
                } else {
                    p.muted
                };
                ui.horizontal(|ui| {
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("{slot} · {name}")).size(10.5),
                        )
                        .truncate(),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.label(
                            egui::RichText::new(&cd_text)
                                .size(10.5)
                                .strong()
                                .color(color),
                        );
                    });
                });
                crate::theme::cooldown_bar(ui, frac, color);
                ui.add_space(2.0);
            }

            ui.add_space(2.0);
            ui.horizontal(|ui| {
                ui.checkbox(
                    &mut self.config.auto_target,
                    egui::RichText::new("Auto-target").size(10.5),
                );
            });
        });

        self.finish_configuration(before, start_requested);
    }

    fn change_camp(&mut self, anchor: Option<crate::combat_input::CampAnchor>) {
        if anchor.is_some() && !self.input_requested() {
            self.enable_anti_away();
        }
        if let Some(runtime) = &self.runtime {
            runtime.set_camp(anchor);
        }
        if self.noncombat_requested {
            // Switch between restricted helpers on a fresh capture. Combat
            // already supports movement and must finish pending confirmations.
            self.suspend_execution();
            self.last_runtime_update = None;
        }
    }

    fn change_patrol(&mut self, route: Option<crate::combat_input::PatrolRoute>) {
        if let Some(ref r) = route {
            crate::combat_log::record(
                "patrol",
                format!(
                    "enabled (dist={:.0}u, start={})",
                    r.distance(),
                    crate::combat_input::PatrolRoute::label(r.start_index)
                ),
            );
        } else if self.runtime.as_ref().and_then(Runtime::patrol).is_some() {
            crate::combat_log::record("patrol", "disabled");
        }
        if route.is_some() && !self.input_requested() {
            self.enable_anti_away();
        }
        if let Some(runtime) = &self.runtime {
            runtime.set_patrol(route);
        }
        if self.noncombat_requested {
            // Switch between restricted helpers on a fresh capture. Combat
            // already supports movement and must finish pending confirmations.
            self.suspend_execution();
            self.last_runtime_update = None;
        }
    }

    fn set_patrol_point(&mut self, index: usize, point: Option<crate::combat_input::CampAnchor>) {
        if index >= 2 {
            return;
        }
        if let Some(ref pt) = point {
            let [x, y, z] = pt.xyz();
            crate::combat_log::record(
                "patrol",
                format!(
                    "set point {} ({x:.1}, {y:.1}, {z:.1})",
                    crate::combat_input::PatrolRoute::label(index)
                ),
            );
        }
        self.patrol_points[index] = point;
        if self.runtime.as_ref().and_then(Runtime::patrol).is_some() {
            self.change_patrol(None);
        }
    }

    fn save_current_patrol(&mut self) {
        let (Some(a), Some(b)) = (&self.patrol_points[0], &self.patrol_points[1]) else {
            return;
        };
        let raw_name = self.patrol_name.trim();
        let name = if raw_name.is_empty() {
            let mut n = self.saved_patrols.len() + 1;
            loop {
                let candidate = format!("Route {n}");
                if !self
                    .saved_patrols
                    .iter()
                    .any(|p| p.name.eq_ignore_ascii_case(&candidate))
                {
                    break candidate;
                }
                n += 1;
            }
        } else {
            raw_name.chars().take(48).collect()
        };
        let entry = crate::settings::SavedPatrol {
            name: name.clone(),
            area: self.patrol_area.clone(),
            a: a.xyz(),
            b: b.xyz(),
        };
        if let Some(existing) = self
            .saved_patrols
            .iter_mut()
            .find(|p| p.name.eq_ignore_ascii_case(&name))
        {
            *existing = entry;
        } else if self.saved_patrols.len() < crate::settings::MAX_SAVED_PATROLS {
            self.saved_patrols.push(entry);
        } else {
            return;
        }
        self.patrol_name.clear();
        self.save_patrols = Some(self.saved_patrols.clone());
        crate::combat_log::record("patrol", format!("saved route '{name}'"));
    }

    fn load_saved_patrol(&mut self, patrol: &crate::settings::SavedPatrol, binding: &Binding) {
        let (Some(a), Some(b)) = (
            crate::combat_input::CampAnchor::from_binding_xyz(binding.clone(), patrol.a),
            crate::combat_input::CampAnchor::from_binding_xyz(binding.clone(), patrol.b),
        ) else {
            return;
        };
        self.patrol_points = [Some(a), Some(b)];
        if self.runtime.as_ref().and_then(Runtime::patrol).is_some() {
            self.change_patrol(None);
        }
        crate::combat_log::record(
            "patrol",
            format!("loaded route '{}' ({:.0}u)", patrol.name, patrol.distance()),
        );
    }

    fn delete_saved_patrol(&mut self, index: usize) {
        if index < self.saved_patrols.len() {
            let removed = self.saved_patrols.remove(index);
            self.save_patrols = Some(self.saved_patrols.clone());
            crate::combat_log::record("patrol", format!("deleted route '{}'", removed.name));
        }
    }

    fn clear_patrol(&mut self) {
        self.patrol_points = [None, None];
        if self.runtime.as_ref().and_then(Runtime::patrol).is_some() {
            self.change_patrol(None);
        }
    }

    fn patrol_controls(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        let p = crate::theme::Palette::of(ui);
        let active_route = self.runtime.as_ref().and_then(Runtime::patrol);
        let target_idx = self
            .runtime
            .as_ref()
            .map_or(0, Runtime::patrol_target)
            .min(1);
        let position = snapshot
            .filter(|_| self.runtime_enabled && !self.inhibited)
            .and_then(|s| {
                crate::combat_input::CampAnchor::capture(&self.config, s, Instant::now())
            });
        let candidate_route = match (&self.patrol_points[0], &self.patrol_points[1]) {
            (Some(a), Some(b)) => {
                crate::combat_input::PatrolRoute::new([a.clone(), b.clone()], position.as_ref())
            }
            _ => None,
        };
        let mut enabled = active_route.is_some();
        let can_toggle = enabled || candidate_route.is_some();
        let status = if let Some(ref route) = active_route {
            let label = crate::combat_input::PatrolRoute::label(target_idx);
            let dist = position
                .as_ref()
                .filter(|cur| cur.binding == route.binding)
                .map(|cur| format!(" {:.0}u", route.points[target_idx].distance_to(cur)))
                .unwrap_or_default();
            format!("-> {label}{dist}")
        } else if let Some(ref route) = candidate_route {
            format!("{:.0}u", route.distance())
        } else if let (Some(a), Some(b)) = (&self.patrol_points[0], &self.patrol_points[1]) {
            if a.binding != b.binding {
                "Area!".into()
            } else {
                format!("{:.0}u!", a.distance_to(b))
            }
        } else if self.patrol_points[0].is_some() {
            "Need B".into()
        } else if self.patrol_points[1].is_some() {
            "Need A".into()
        } else {
            String::new()
        };
        ui.horizontal(|ui| {
            crate::theme::section_title(ui, "Patrol");
            ui.small(status);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let toggle = crate::theme::toggle_switch(ui, &mut enabled, can_toggle)
                    .on_hover_text("Walk back and forth between points A and B (turns Camp off). Turn off to pause; Stop cancels.")
                    .on_disabled_hover_text("Set both points A and B in the same area.");
                if toggle.changed() {
                    self.change_patrol(if enabled {
                        candidate_route.clone()
                    } else {
                        None
                    });
                }
            });
        });
        ui.horizontal_wrapped(|ui| {
            for (index, label) in [(0usize, "A"), (1usize, "B")] {
                let is_set = self.patrol_points[index].is_some();
                let caption = if is_set {
                    format!("Set {label} *")
                } else {
                    format!("Set {label}")
                };
                let mut button = egui::Button::new(egui::RichText::new(caption).size(10.5));
                if is_set {
                    button = button.stroke(egui::Stroke::new(1.0, p.accent));
                }
                let hover = match (&self.patrol_points[index], &position) {
                    (Some(pt), Some(cur)) if pt.binding == cur.binding => {
                        format!(
                            "Point {label} set ({:.0}u away). Click to replace.",
                            pt.distance_to(cur)
                        )
                    }
                    (Some(_), _) => format!("Point {label} set. Click to replace."),
                    (None, Some(_)) => {
                        format!("Save your current position as patrol point {label}.")
                    }
                    (None, None) => "Waiting for a fresh player position.".into(),
                };
                if ui
                    .add_enabled(position.is_some(), button)
                    .on_hover_text(hover)
                    .clicked()
                {
                    self.set_patrol_point(index, position.clone());
                }
            }
            if self.patrol_points.iter().any(Option::is_some)
                && ui
                    .add(egui::Button::new(egui::RichText::new("Clear").size(10.5)))
                    .on_hover_text("Clear patrol points A and B and stop Patrol.")
                    .clicked()
            {
                self.clear_patrol();
            }
        });
        if candidate_route.is_some() {
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.patrol_name)
                        .hint_text("Route name")
                        .desired_width(82.0)
                        .font(egui::TextStyle::Small),
                );
                let can_save = self.saved_patrols.len() < crate::settings::MAX_SAVED_PATROLS
                    || self
                        .saved_patrols
                        .iter()
                        .any(|p| p.name.eq_ignore_ascii_case(self.patrol_name.trim()));
                if ui
                    .add_enabled(
                        can_save,
                        egui::Button::new(egui::RichText::new("Save").size(10.5)),
                    )
                    .on_hover_text("Save points A and B for quick reloading.")
                    .clicked()
                {
                    self.save_current_patrol();
                }
            });
        }
        if !self.saved_patrols.is_empty() {
            let live_binding = position.as_ref().map(|pos| pos.binding.clone());
            let mut to_load = None;
            let mut to_delete = None;
            egui::CollapsingHeader::new(
                egui::RichText::new(format!("Saved ({})", self.saved_patrols.len())).size(10.5),
            )
            .id_salt(("saved_patrols", ui.id()))
            .default_open(self.patrol_points.iter().all(Option::is_none))
            .show(ui, |ui| {
                for (index, patrol) in self.saved_patrols.iter().enumerate() {
                    let meta = if patrol.area.is_empty() {
                        format!("{:.0}u", patrol.distance())
                    } else {
                        format!("{} {:.0}u", patrol.area, patrol.distance())
                    };
                    ui.horizontal_wrapped(|ui| {
                        ui.label(egui::RichText::new(&patrol.name).size(10.5).strong())
                            .on_hover_text(meta);
                        if ui
                            .add_enabled(
                                live_binding.is_some(),
                                egui::Button::new(egui::RichText::new("Load").size(10.0)),
                            )
                            .on_hover_text("Load A and B from this saved route (keeps Patrol off).")
                            .clicked()
                        {
                            to_load = Some(patrol.clone());
                        }
                        if ui
                            .add(egui::Button::new(egui::RichText::new("Del").size(10.0)))
                            .on_hover_text("Delete this saved route.")
                            .clicked()
                        {
                            to_delete = Some(index);
                        }
                    });
                }
            });
            if let (Some(patrol), Some(binding)) = (to_load, live_binding.as_ref()) {
                self.load_saved_patrol(&patrol, binding);
            }
            if let Some(index) = to_delete {
                self.delete_saved_patrol(index);
            }
        }
    }

    fn camp_toggle(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        let anchor = self.runtime.as_ref().and_then(Runtime::camp);
        let position = snapshot
            .filter(|_| self.runtime_enabled && !self.inhibited)
            .and_then(|s| {
                crate::combat_input::CampAnchor::capture(&self.config, s, Instant::now())
            });
        let mut enabled = anchor.is_some();
        let can_change = enabled || position.is_some();
        ui.horizontal(|ui| {
            crate::theme::section_title(ui, "Camp");
            // Keep the switch's egui ID stable as distance appears or disappears.
            let distance = anchor.as_ref().zip(position.as_ref())
                .filter(|(anchor, current)| anchor.binding == current.binding)
                .map(|(anchor, current)| format!("{:.0}u", anchor.distance_to(current)))
                .unwrap_or_default();
            ui.small(distance);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let toggle = crate::theme::toggle_switch(ui, &mut enabled, can_change)
                    .on_hover_text("Save your position and return when over 100 units away, even with Auto Combat off. Turn off to clear.")
                    .on_disabled_hover_text("Waiting for a fresh player position.");
                if toggle.changed() {
                    self.change_camp(if enabled { position } else { None });
                }
            });
        });
    }

    pub fn show(&mut self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        self.show_with_dock(ui, snapshot, false);
    }

    pub fn show_with_dock(
        &mut self,
        ui: &mut egui::Ui,
        snapshot: Option<&Snapshot>,
        dock_visible: bool,
    ) {
        let p = crate::theme::Palette::of(ui);
        let before = self.config.clone();
        let ready = self.config.rules.is_empty() || experimental_rules_ready(&self.config).is_ok();
        let mut enabled = self.automatic_combat_on();
        let mut start_requested = false;

        crate::theme::card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.strong("Combat");
                ui.small(self.activity_label());
                if !self.input_requested()
                    && self.runtime_enabled
                    && ui.small_button("Resume anti-away")
                        .on_hover_text("Reset any input fault and request anti-away only after a fresh gameplay check.")
                        .clicked()
                {
                    self.resume_anti_away();
                }
                let (state_fg, state_bg) = match self.status.state {
                    State::Armed | State::Executing => (p.green, p.green_bg),
                    State::Blocked => (p.amber, p.amber_bg),
                    _ => (p.muted, p.track_bg),
                };
                crate::theme::pill(ui, &format!("{:?}", self.status.state), state_fg, state_bg);
                if dock_visible {
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Load slot 2/3 preset").clicked() {
                            self.load_ability_preset();
                        }
                    });
                }
            });
            ui.add(
                egui::Label::new(
                    egui::RichText::new(&self.status.reason)
                        .size(11.0)
                        .color(p.muted),
                )
                .truncate(),
            )
            .on_hover_text(&self.status.reason);
            if !dock_visible {
                ui.add_space(3.0);
                ui.horizontal_wrapped(|ui| {
                    let response = ui.add_enabled(
                        enabled || (self.runtime_enabled && ready),
                        egui::Checkbox::new(&mut enabled, "Automatic combat (this session)"),
                    );
                    if response.changed() {
                        if enabled {
                            start_requested = true;
                        } else {
                            self.combat_off();
                        }
                    }
                });
                self.camp_toggle(ui, snapshot);
                self.patrol_controls(ui, snapshot);
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .button("Stop combat, Camp, Patrol and anti-away")
                        .clicked()
                    {
                        self.stop();
                        start_requested = false;
                    }
                    if ui.button("Load slot 2/3 preset").clicked() {
                        self.load_ability_preset();
                    }
                });
            }
            ui.add(
                egui::Label::new(
                    egui::RichText::new(
                        "Runs in the background without a cast-count or duration limit · Anti-away moves the camera every 30s even with combat off · Ctrl+Shift+F9 stops all inputs.",
                    )
                    .size(10.5)
                    .color(p.muted),
                )
                .truncate(),
            );
            let notice = if self.input_requested() && self.status.state == State::Blocked {
                Some(if self.noncombat_requested {
                    "Anti-away is held. Resolve the issue, stop inputs, then use Resume anti-away."
                        .to_owned()
                } else {
                    "Combat is held. Resolve the reported issue, then toggle off and on to explicitly reset it.".to_owned()
                })
            } else if self.inhibited {
                Some(
                    "Waiting for a connected, unpaused game; the enabled toggle is retained."
                        .to_owned(),
                )
            } else if !ready {
                experimental_rules_ready(&self.config).err()
            } else {
                None
            };
            // Reserve a fixed single-line slot so transient notices never shift cards below.
            ui.allocate_ui_with_layout(
                egui::vec2(ui.available_width(), 16.0),
                egui::Layout::left_to_right(egui::Align::Center),
                |ui| {
                    if let Some(msg) = notice {
                        ui.add(
                            egui::Label::new(egui::RichText::new(&msg).size(11.0).color(p.amber))
                                .truncate(),
                        )
                        .on_hover_text(&msg);
                    }
                },
            );
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if self.config.rules.is_empty() {
                    ui.small("Turning on loads Birds' Blitz (2) and Gravity Well (3).");
                } else {
                    for slot in [2, 3] {
                        if let Some(rule) = self
                            .config
                            .rules
                            .iter_mut()
                            .find(|r| r.action.kind == ActionKind::Ability(slot))
                        {
                            ui.checkbox(&mut rule.enabled, format!("{} ({slot})", rule.name));
                        }
                    }
                }
                ui.checkbox(&mut self.config.auto_target, "Auto-target hostile in range");
                ui.checkbox(&mut self.config.enabled, "Observe nearby NPCs")
                    .on_hover_text("Anti-away still requires gameplay observations while active.");
            });
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if let Some(mut max_range) = self.config.auto_combat_range() {
                    ui.label(egui::RichText::new("Max range").size(11.0).color(p.muted));
                    let changed = ui
                        .add(
                            egui::DragValue::new(&mut max_range)
                                .speed(25.0)
                                .range(100.0..=1500.0)
                                .fixed_decimals(0),
                        )
                        .on_hover_text(
                            "Caps enter_range and hard_range for slot 2/3 rules to avoid long-range or out-of-sight targets.",
                        )
                        .changed();
                    if changed {
                        for rule in self
                            .config
                            .rules
                            .iter_mut()
                            .filter(|r| matches!(r.action.kind, ActionKind::Ability(2 | 3)))
                        {
                            rule.enter_range = max_range;
                            rule.hard_range = max_range;
                            rule.exit_range = max_range + 50.0;
                        }
                    }
                    ui.separator();
                }
                let mut dz_enabled = self.config.max_vertical_delta.is_some();
                if ui
                    .checkbox(&mut dz_enabled, "Max |ΔZ|")
                    .on_hover_text(
                        "Rejects targets more than this vertical distance above or below your character (helps avoid targeting across floors or roofs).",
                    )
                    .changed()
                {
                    self.config.max_vertical_delta = dz_enabled.then_some(350.0);
                }
                if let Some(max_dz) = &mut self.config.max_vertical_delta {
                    ui.add(
                        egui::DragValue::new(max_dz)
                            .speed(10.0)
                            .range(50.0..=2000.0)
                            .fixed_decimals(0),
                    );
                }
            });
        });

        if !dock_visible {
            ui.add_space(4.0);
            crate::theme::card(ui, |ui| {
                let status_text = snapshot
                    .map(|s| s.player.ability_status.as_str())
                    .filter(|s| !s.is_empty())
                    .unwrap_or("Waiting for ability observation");
                ui.horizontal(|ui| {
                    crate::theme::section_title(ui, "Ability Readiness");
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(status_text).size(10.5).color(p.muted),
                            )
                            .truncate(),
                        )
                        .on_hover_text(status_text);
                    });
                });
                let now = Instant::now();
                ui.columns(2, |cols| {
                    for (idx, slot) in [2u8, 3u8].into_iter().enumerate() {
                        let col = &mut cols[idx];
                        let (name, cd_text, frac, is_ready) = self.slot_readiness(snapshot, slot);
                        let color = if is_ready {
                            p.green
                        } else if frac > 0.0 {
                            p.amber
                        } else {
                            p.muted
                        };
                        col.horizontal(|ui| {
                            ui.add(
                                egui::Label::new(
                                    egui::RichText::new(format!("Slot {slot} · {name}")).strong(),
                                )
                                .truncate(),
                            );
                            ui.with_layout(
                                egui::Layout::right_to_left(egui::Align::Center),
                                |ui| {
                                    ui.label(
                                        egui::RichText::new(&cd_text)
                                            .monospace()
                                            .strong()
                                            .color(color),
                                    );
                                },
                            );
                        });
                        let res_text = snapshot
                            .and_then(|s| {
                                s.player.abilities.iter().find(|a| a.slot == slot).map(|a| {
                                    bool_text(&a.resources_ready, s, now, self.config.freshness_ms)
                                })
                            })
                            .unwrap_or("Unknown");
                        col.label(
                            egui::RichText::new(format!("Resources: {res_text}"))
                                .size(10.5)
                                .color(p.muted),
                        );
                        crate::theme::cooldown_bar(col, frac, color);
                    }
                });
            });
        }

        ui.add_space(4.0);
        crate::theme::card(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                crate::theme::section_title(ui, "Nearby NPCs");
                ui.add_space(6.0);
                ui.label(egui::RichText::new("Radius").size(11.0).color(p.muted));
                if let Some(range) = self.config.auto_combat_range() {
                    ui.label(format!("{range:.0}"))
                        .on_hover_text("Matches Auto Combat Max range");
                } else {
                    ui.add(
                        egui::DragValue::new(&mut self.config.display_radius)
                            .range(1.0..=1_000_000.0)
                            .speed(10.),
                    );
                }
                ui.checkbox(&mut self.only_monsters, "Monsters only");
            });
            self.roster(ui, snapshot);
            ui.label(
                egui::RichText::new(
                    "Distances use game units. Unknown relationships are never treated as hostile.",
                )
                .size(10.5)
                .color(p.muted),
            );
        });
        ui.add_space(4.0);
        egui::CollapsingHeader::new("Advanced rules and diagnostics").show(ui, |ui| {
        if let Some(intent) = &self.evaluation.intent {
            ui.label(format!(
                "Dry-run proposal: rule {} / {:?}; no game outcome is established",
                intent.rule_id, intent.action.kind
            ));
        } else {
            ui.label("Dry run: no eligible action");
        }
        egui::CollapsingHeader::new("Decision reasons")
            .default_open(false)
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
        });
        self.finish_configuration(before, start_requested);
    }
    fn roster(&self, ui: &mut egui::Ui, snapshot: Option<&Snapshot>) {
        let p = crate::theme::Palette::of(ui);
        if self.inhibited {
            ui.allocate_ui(egui::vec2(ui.available_width(), 240.0), |ui| {
                ui.label("Observations suspended.");
            });
            return;
        }
        let Some(snapshot) = snapshot.filter(|_| self.config.enabled) else {
            ui.allocate_ui(egui::vec2(ui.available_width(), 240.0), |ui| {
                ui.label("No combat observation available.");
            });
            return;
        };
        let now = Instant::now();
        let age = now.saturating_duration_since(snapshot.capture_start);
        let stale =
            now >= snapshot.expires_at || age > Duration::from_millis(self.config.freshness_ms);
        // Also filter the previous capture immediately when Max range shrinks.
        let radius = self.config.roster_radius();
        let mut rows: Vec<_> = snapshot
            .entities
            .iter()
            .take(MAX_ENTITIES)
            .filter_map(|entity| {
                let distance = display_distance(snapshot, entity, now, self.config.freshness_ms)?;
                (distance <= radius).then_some((entity, distance))
            })
            .collect();
        rows.sort_by(|a, b| a.1.total_cmp(&b.1));
        let obs_summary = format!(
            "Obs #{} · {:>4} ms{} · {:?} · {} sightings",
            snapshot.sequence,
            age.as_millis(),
            if stale { " STALE" } else { "" },
            snapshot.coverage,
            rows.len()
        );
        ui.add(
            egui::Label::new(
                egui::RichText::new(&obs_summary)
                    .monospace()
                    .size(10.5)
                    .color(p.muted),
            )
            .truncate(),
        );
        let target = snapshot
            .player
            .current_target
            .as_ref()
            .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
            .map(|f| f.value);
        ui.add(
            egui::Label::new(
                egui::RichText::new(match target {
                    Some(_) => "Current game target: observed (marked in the roster when present)",
                    None => "Current game target: unknown",
                })
                .size(11.0),
            )
            .truncate(),
        );
        egui::ScrollArea::both()
            .id_salt("combat-roster-scroll")
            .auto_shrink([false, false])
            .min_scrolled_height(220.0)
            .max_height(220.0)
            .show(ui, |ui| {
                egui::Grid::new("combat-roster")
                    .striped(true)
                    .min_col_width(52.0)
                    .show(ui, |ui| {
                        for label in [
                            "NPC / entity",
                            "Class",
                            "Dist",
                            "Hostile",
                            "Targetable",
                            "Alive",
                            "HP",
                            "Atk",
                            "Age",
                        ] {
                            ui.strong(label);
                        }
                        ui.end_row();
                        let mut shown = 0;
                        for (entity, distance) in rows {
                            let class_val = entity
                                .classification
                                .as_ref()
                                .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
                                .map(|f| f.value);
                            if self.only_monsters && class_val != Some(Classification::Monster) {
                                continue;
                            }
                            shown += 1;
                            let npc = entity
                                .npc
                                .as_ref()
                                .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
                                .map(|f| f.value);
                            let fallback = match npc {
                                Some(true) => "NPC candidate",
                                Some(false) => "Player candidate",
                                None => "Unknown entity",
                            };
                            let name = entity
                                .name
                                .as_ref()
                                .filter(|f| fresh(f, snapshot, now, self.config.freshness_ms))
                                .map(|f| f.value.as_str())
                                .unwrap_or(fallback);
                            let display_name = format!(
                                "{}{}",
                                if target == Some(entity.key) {
                                    "[T] "
                                } else {
                                    ""
                                },
                                name
                            );
                            ui.add_sized(
                                [150.0, 16.0],
                                egui::Label::new(display_name).truncate(),
                            );
                            let class = class_val.map(|v| format!("{v:?}")).unwrap_or_else(|| {
                                if npc == Some(true) {
                                    "NPC; relationship unknown".into()
                                } else {
                                    "Unknown".into()
                                }
                            });
                            ui.label(class);
                            ui.label(
                                egui::RichText::new(
                                    format!("{distance:>6.1}{}", if stale { "*" } else { "" })
                                )
                                .monospace(),
                            );
                            ui.label(bool_text(
                                &entity.hostile,
                                snapshot,
                                now,
                                self.config.freshness_ms,
                            ));
                            ui.label(bool_text(
                                &entity.targetable,
                                snapshot,
                                now,
                                self.config.freshness_ms,
                            ));
                            ui.label(bool_text(
                                &entity.alive,
                                snapshot,
                                now,
                                self.config.freshness_ms,
                            ));
                            ui.label(
                                egui::RichText::new(
                                    entity
                                        .health
                                        .as_ref()
                                        .filter(|f| {
                                            fresh(f, snapshot, now, self.config.freshness_ms)
                                                && f.value.is_finite()
                                                && (0.0..=1.0).contains(&f.value)
                                        })
                                        .map(|f| format!("{:>3.0}%", f.value * 100.))
                                        .unwrap_or_else(|| " -- ".into()),
                                )
                                .monospace(),
                            );
                            ui.label(bool_text(
                                &entity.attacking,
                                snapshot,
                                now,
                                self.config.freshness_ms,
                            ));
                            ui.label(
                                egui::RichText::new(
                                    entity
                                        .position
                                        .as_ref()
                                        .map(|f| {
                                            format!(
                                                "{:>4}ms{}",
                                                now.saturating_duration_since(f.observed_at)
                                                    .as_millis(),
                                                if fresh(
                                                    f,
                                                    snapshot,
                                                    now,
                                                    self.config.freshness_ms
                                                ) && !stale
                                                {
                                                    ""
                                                } else {
                                                    "*"
                                                }
                                            )
                                        })
                                        .unwrap_or_else(|| "  --  ".into()),
                                )
                                .monospace(),
                            );
                            ui.end_row();
                        }
                        if shown == 0 {
                            ui.label(if self.only_monsters {
                                "No monsters in the selected proximity filter."
                            } else {
                                "No candidates in the selected proximity filter; incomplete coverage does not prove absence."
                            });
                            ui.end_row();
                        }
                    });
            });
    }
}
fn experimental_rules_ready(config: &Config) -> Result<(), String> {
    config.validate()?;
    let expected = Config::ability_test();
    let enabled: Vec<_> = config.rules.iter().filter(|r| r.enabled).collect();
    if enabled.is_empty() {
        return Err("Enable Birds' Blitz or Gravity Well to start".into());
    }
    let mut slots = std::collections::BTreeSet::new();
    if enabled.iter().any(|rule| {
        let ActionKind::Ability(slot) = rule.action.kind else {
            return true;
        };
        !slots.insert(slot)
            || rule.predicate != Predicate::TargetHostile
            || !expected
                .rules
                .iter()
                .any(|known| known.action == rule.action)
    }) {
        return Err("This experiment supports only the slot 2/3 preset. Load the preset or disable other rules.".into());
    }
    Ok(())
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
    r.enter_range = r.enter_range.min(1500.0);
    radius(ui, "Exit radius (game units)", &mut r.exit_range);
    r.exit_range = r.exit_range.min(1550.0);
    radius(ui, "Hard action limit (game units)", &mut r.hard_range);
    r.hard_range = r.hard_range.min(1500.0);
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
        assert!(text.contains("Automatic combat (this session)"));
        assert!(text.contains("Runs in the background without a cast-count or duration limit"));
        assert!(!view.experimental);
        assert!(view.experimental_start.is_none());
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
    fn poll_inert(
        view: &mut CombatView,
        ctx: &egui::Context,
        snapshot: Option<&Snapshot>,
        inhibited: bool,
    ) {
        if let Some(runtime) = &view.runtime {
            runtime.test_complete_cancellation();
        }
        view.poll(ctx, snapshot, inhibited);
    }
    fn inert_experiment(config: Config) -> CombatView {
        let mut view = CombatView::new(config, false);
        view.runtime_enabled = true;
        view.experimental = true;
        view.runtime = Some(Runtime::experimental_without_worker());
        view
    }
    #[test]
    fn noncombat_requested_uses_fresh_gameplay_without_persisting_combat_or_resuming_after_stop() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::default());
        let ctx = egui::Context::default();
        let stale = observation(Instant::now());
        view.enable_anti_away();
        assert!(view.needs_observation());
        assert!(!view.config.enabled);
        assert!(!view.automatic_combat_on());
        poll_inert(&mut view, &ctx, Some(&stale), false);
        assert!(!view.allow_inputs);
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(view.allow_inputs);
        assert!(view.runtime.as_ref().unwrap().test_has_arm_request());
        assert!(view.execution_evaluation.intent.is_none());
        assert!(view.take_save().is_none());
        poll_inert(&mut view, &ctx, None, true);
        assert!(!view.allow_inputs);
        assert!(view.noncombat_requested);
        crate::combat_input::emergency_stop();
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(!view.needs_observation());
        assert!(!view.allow_inputs);
        assert!(!view.runtime.as_ref().unwrap().test_has_arm_request());
        view.enable_anti_away();
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(view.allow_inputs);
        view.stop();
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(!view.input_requested());
        assert!(!view.allow_inputs);
    }

    #[test]
    fn activity_start_does_not_clear_fault_but_explicit_resume_can_reset_it() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::default());
        let ctx = egui::Context::default();
        view.runtime
            .as_ref()
            .unwrap()
            .test_publish(State::Blocked, "uncertain outcome");
        view.enable_anti_away();
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert_eq!(view.status.state, State::Blocked);
        assert!(!view.allow_inputs);
        view.stop();
        view.resume_anti_away();
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(view.allow_inputs && view.noncombat_requested && !view.requested_on);
    }

    fn camp_observation() -> Snapshot {
        let mut s = observation(Instant::now());
        s.binding.build = crate::native::PROFILE_ID.into();
        s.binding.profile = crate::native::COMBAT_ACTION_PROFILE.into();
        s
    }

    #[test]
    fn camp_resume_uses_its_own_timer_and_still_needs_a_new_capture() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::default());
        let ctx = egui::Context::default();
        view.enable_anti_away();
        let snapshot = camp_observation();
        let anchor =
            crate::combat_input::CampAnchor::capture(&view.config, &snapshot, Instant::now())
                .unwrap();
        view.change_camp(Some(anchor));
        let before = camp_observation();
        poll_inert(&mut view, &ctx, Some(&before), false);
        assert!(view.allow_inputs);
        view.suspend_execution();
        let start = view.recovery_capture_after.unwrap();
        let retry = view.resume_at.unwrap();
        assert!(retry > start && retry < start + Duration::from_secs(1));
        poll_inert(&mut view, &ctx, Some(&camp_observation()), false);
        assert!(!view.allow_inputs);
        view.resume_at = Some(Instant::now());
        poll_inert(&mut view, &ctx, Some(&before), false);
        assert!(!view.allow_inputs);
        let mut next = camp_observation();
        next.sequence = before.sequence + 1;
        poll_inert(&mut view, &ctx, Some(&next), false);
        assert!(view.allow_inputs && !view.automatic_combat_on());
    }

    #[test]
    fn combat_off_preserves_camp_and_requires_a_fresh_noncombat_arm() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        let ctx = egui::Context::default();
        view.enable_anti_away();
        view.begin_experimental_session().unwrap();
        let snapshot = camp_observation();
        poll_inert(&mut view, &ctx, Some(&snapshot), false);
        assert!(view.allow_inputs && view.requested_on && !view.noncombat_requested);
        let anchor =
            crate::combat_input::CampAnchor::capture(&view.config, &snapshot, Instant::now())
                .unwrap();
        view.change_camp(Some(anchor.clone()));
        view.combat_off();
        assert!(view.noncombat_requested && !view.requested_on);
        assert_eq!(
            view.runtime.as_ref().unwrap().camp().as_deref(),
            Some(&anchor)
        );
        poll_inert(&mut view, &ctx, Some(&snapshot), false);
        assert!(!view.allow_inputs);
        poll_inert(&mut view, &ctx, Some(&camp_observation()), false);
        assert!(view.allow_inputs && !view.automatic_combat_on());
        assert!(view.execution_evaluation.intent.is_none());
        assert!(view.runtime.as_ref().unwrap().camp().is_some());
        view.begin_experimental_session().unwrap();
        assert!(view.requested_on && view.runtime.as_ref().unwrap().camp().is_some());
        let mut other = camp_observation();
        other.binding.process_start += 1;
        poll_inert(&mut view, &ctx, Some(&other), false);
        assert!(view.runtime.as_ref().unwrap().camp().is_none());
    }

    #[test]
    fn dock_camp_toggle_below_combat_works_without_rules_and_stop_clears_it() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let ctx = egui::Context::default();
        let mut view = inert_experiment(Config::default());
        view.enable_anti_away();
        let render = |view: &mut CombatView, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(168., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| view.dock_ui(ui, Some(&camp_observation())),
            );
            output.textures_delta.clear();
            output
        };
        let layout = render(&mut view, vec![]);
        let row = |label: &str| {
            layout
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos.y + text.galley.size().y / 2.)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let y = row("CAMP");
        assert!(y > row("AUTO COMBAT"));
        let pos = layout
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.center().y - y).abs() < 4. && rect.rect.width() == 30. =>
                {
                    Some(rect.rect.center())
                }
                _ => None,
            })
            .unwrap();
        for expected in [true, false, true] {
            for pressed in [true, false] {
                let _ = render(
                    &mut view,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                );
            }
            assert_eq!(view.runtime.as_ref().unwrap().camp().is_some(), expected);
            assert!(!view.automatic_combat_on() && view.config.rules.is_empty());
        }
        crate::combat_input::emergency_stop();
        poll_inert(&mut view, &ctx, Some(&camp_observation()), false);
        assert!(view.runtime.as_ref().unwrap().camp().is_none());
        assert!(!view.input_requested());
    }

    #[test]
    fn dock_patrol_sets_points_toggles_excludes_camp_and_clears_on_stop_or_binding_change() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let ctx = egui::Context::default();
        let mut view = inert_experiment(Config::default());
        view.enable_anti_away();
        let snap_at = |x: f64, seq: u64| {
            let mut s = camp_observation();
            s.sequence = seq;
            s.player.position.as_mut().unwrap().value.xyz = [x, 0., 0.];
            s
        };
        let render = |view: &mut CombatView, snap: &Snapshot, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(168., 600.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| view.dock_ui(ui, Some(snap)),
            );
            output.textures_delta.clear();
            output
        };
        let click_at = |view: &mut CombatView, snap: &Snapshot, pos: egui::Pos2| {
            for pressed in [true, false] {
                let _ = render(
                    view,
                    snap,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                );
            }
        };
        let text_center = |out: &egui::FullOutput, label: &str| {
            out.shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::Shape::Text(text) if text.galley.text() == label => {
                        Some(text.pos + text.galley.size() / 2.)
                    }
                    _ => None,
                })
                .unwrap()
        };
        let s_a = snap_at(0., 1);
        let out = render(&mut view, &s_a, vec![]);
        let patrol_y = text_center(&out, "PATROL").y;
        assert!(patrol_y > text_center(&out, "CAMP").y);
        let toggle_pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.center().y - patrol_y).abs() < 4. && rect.rect.width() == 30. =>
                {
                    Some(rect.rect.center())
                }
                _ => None,
            })
            .unwrap();
        // Clicking toggle before setting both points does nothing.
        click_at(&mut view, &s_a, toggle_pos);
        assert!(view.runtime.as_ref().unwrap().patrol().is_none());

        // Set A at x=0, then Set B at x=300.
        let set_a_pos = text_center(&out, "Set A");
        click_at(&mut view, &s_a, set_a_pos);
        assert!(view.patrol_points[0].is_some() && view.patrol_points[1].is_none());
        let s_b = snap_at(300., 2);
        let out = render(&mut view, &s_b, vec![]);
        let set_b_pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Text(text)
                    if text.galley.text() == "Set B" && text.pos.y > patrol_y + 10. =>
                {
                    Some(text.pos + text.galley.size() / 2.)
                }
                _ => None,
            })
            .unwrap();
        click_at(&mut view, &s_b, set_b_pos);
        assert!(view.patrol_points[0].is_some() && view.patrol_points[1].is_some());

        // Enable Camp first, then toggle Patrol ON -> Patrol replaces Camp.
        let camp_anchor =
            crate::combat_input::CampAnchor::capture(&view.config, &s_b, Instant::now()).unwrap();
        view.change_camp(Some(camp_anchor));
        assert!(view.runtime.as_ref().unwrap().camp().is_some());
        let out = render(&mut view, &s_b, vec![]);
        let patrol_y = text_center(&out, "PATROL").y;
        let toggle_pos = out
            .shapes
            .iter()
            .find_map(|shape| match &shape.shape {
                egui::Shape::Rect(rect)
                    if (rect.rect.center().y - patrol_y).abs() < 4. && rect.rect.width() == 30. =>
                {
                    Some(rect.rect.center())
                }
                _ => None,
            })
            .unwrap();
        click_at(&mut view, &s_b, toggle_pos);
        let route = view.runtime.as_ref().unwrap().patrol().unwrap();
        assert!(view.runtime.as_ref().unwrap().camp().is_none());
        assert_eq!(route.start_index, 0);

        // Stop disables Patrol (but keeps points for quick resume).
        crate::combat_input::emergency_stop();
        poll_inert(&mut view, &ctx, Some(&s_b), false);
        assert!(view.runtime.as_ref().unwrap().patrol().is_none());
        assert!(view.patrol_points.iter().all(Option::is_some));

        // Re-enable and verify binding change clears both active Patrol and saved points.
        view.enable_anti_away();
        click_at(&mut view, &s_b, toggle_pos);
        assert!(view.runtime.as_ref().unwrap().patrol().is_some());
        let mut other = snap_at(300., 3);
        other.binding.process_start += 1;
        poll_inert(&mut view, &ctx, Some(&other), false);
        assert!(view.runtime.as_ref().unwrap().patrol().is_none());
        assert!(view.patrol_points.iter().all(Option::is_none));
    }

    #[test]
    fn saved_patrol_round_trips_long_route_without_auto_arming() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::default());
        let s_a = camp_observation();
        let mut s_b = camp_observation();
        s_b.player.position.as_mut().unwrap().value.xyz = [-2581.5, 10202.3, 154.5];
        let mut s_a = s_a;
        s_a.player.position.as_mut().unwrap().value.xyz = [-2481.4, -10260.5, 156.5];
        let a =
            crate::combat_input::CampAnchor::capture(&view.config, &s_a, Instant::now()).unwrap();
        let b =
            crate::combat_input::CampAnchor::capture(&view.config, &s_b, Instant::now()).unwrap();
        view.set_patrol_area(Some("MMET101"));
        view.set_patrol_point(0, Some(a));
        view.set_patrol_point(1, Some(b));
        view.patrol_name = "Long loop".into();
        view.save_current_patrol();
        let saved = view.take_saved_patrols().unwrap();
        assert_eq!(saved.len(), 1);
        assert_eq!(saved[0].name, "Long loop");
        assert_eq!(saved[0].area, "MMET101");
        assert!(saved[0].distance() > 20_400.0);

        view.clear_patrol();
        assert!(view.patrol_points.iter().all(Option::is_none));
        view.load_saved_patrol(&saved[0], &s_b.binding);
        assert!(view.patrol_points.iter().all(Option::is_some));
        // Loading never auto-arms movement.
        assert!(view.runtime.as_ref().unwrap().patrol().is_none());

        view.delete_saved_patrol(0);
        assert!(view.take_saved_patrols().unwrap().is_empty());
    }

    #[test]
    fn checkbox_enables_the_session_and_turning_it_off_cancels_active_permission() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::default());
        let ctx = egui::Context::default();
        let render = |view: &mut CombatView, events: Vec<egui::Event>| {
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1600., 1200.),
                    )),
                    events,
                    ..Default::default()
                },
                |ui| view.show(ui, None),
            );
            output.textures_delta.clear();
            output
        };
        let click = |view: &mut CombatView| {
            let output = render(view, vec![]);
            let pos = output
                .shapes
                .iter()
                .find_map(|shape| match &shape.shape {
                    egui::epaint::Shape::Text(text)
                        if text.galley.text() == "Automatic combat (this session)" =>
                    {
                        Some(text.pos + text.galley.size() * 0.5)
                    }
                    _ => None,
                })
                .expect("Combat toggle is visible");
            for pressed in [true, false] {
                let _ = render(
                    view,
                    vec![
                        egui::Event::PointerMoved(pos),
                        egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed,
                            modifiers: egui::Modifiers::default(),
                        },
                    ],
                );
            }
        };
        assert!(!view.automatic_combat_on());
        click(&mut view);
        assert!(view.automatic_combat_on());
        assert!(view.experimental_start.is_some());
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(view.allow_inputs);
        click(&mut view);
        assert!(!view.automatic_combat_on());
        assert!(!view.allow_inputs);
        assert!(view.experimental_start.is_none());
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(!view.automatic_combat_on());
    }
    #[test]
    fn explicit_start_survives_preset_save_then_waits_for_observations_and_stop_cancels_it() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::default());
        assert!(!view.allow_inputs);
        assert!(view.experimental_start.is_none());
        let before = view.config.clone();
        view.finish_configuration(before, true);
        assert!(view.config.enabled);
        assert_eq!(view.config.rules, Config::ability_test().rules);
        assert!(view.take_save().is_some());
        assert!(view.experimental_start.is_some());
        assert!(!view.allow_inputs);
        let ctx = egui::Context::default();
        poll_inert(&mut view, &ctx, None, false);
        assert!(!view.allow_inputs);
        assert!(view.experimental_start.is_some());
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(view.allow_inputs);
        assert!(view.experimental_start.is_none());
        view.stop();
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(!view.allow_inputs);

        view.finish_configuration(view.config.clone(), true);
        assert!(view.experimental_start.is_some());
        view.stop();
        assert!(view.experimental_start.is_none());
    }
    #[test]
    fn edits_preserve_requested_toggle_but_preferences_reset_turns_it_off() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut config = Config::ability_test();
        config.auto_target = false;
        let mut view = inert_experiment(config);
        view.finish_configuration(view.config.clone(), true);
        assert!(!view.config.auto_target);

        let before = view.config.clone();
        view.config.rules[0].enabled = false;
        view.finish_configuration(before, false);
        assert!(view.experimental_start.is_none());
        assert!(!view.allow_inputs);
        assert!(view.automatic_combat_on());

        view.load_ability_preset();
        assert!(!view.config.auto_target);
        view.replace_config(Config::default());
        assert!(!view.automatic_combat_on());
        view.finish_configuration(view.config.clone(), true);
        assert!(view.experimental_start.is_some());
        assert!(!view.config.auto_target);

        view.stop();
    }
    #[test]
    fn temporary_inhibition_retains_toggle_and_resumes_only_after_cooldown_and_new_capture() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        let ctx = egui::Context::default();
        view.finish_configuration(view.config.clone(), true);
        let initial = observation(Instant::now());
        poll_inert(&mut view, &ctx, Some(&initial), false);
        assert!(view.allow_inputs);
        poll_inert(&mut view, &ctx, None, true);
        assert!(view.automatic_combat_on());
        assert!(!view.allow_inputs);
        assert_eq!(view.status.state, State::CoolingDown);
        let original_retry = view.resume_at.unwrap();
        poll_inert(&mut view, &ctx, None, true);
        assert_eq!(view.resume_at.unwrap(), original_retry);
        let mut fresh = observation(Instant::now());
        fresh.sequence = 2;
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        assert!(!view.allow_inputs); // Cooldown has not elapsed.
        view.resume_at = Some(Instant::now() - Duration::from_millis(1));
        poll_inert(&mut view, &ctx, Some(&initial), false);
        assert!(!view.allow_inputs); // Old capture/sequence cannot reauthorize.
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        assert!(view.allow_inputs);
        assert!(view.automatic_combat_on());
        view.stop();
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        assert!(!view.automatic_combat_on());
        assert!(!view.allow_inputs);
    }
    #[test]
    fn emergency_stop_turns_off_requested_combat_and_cancels_automatic_recovery() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        let ctx = egui::Context::default();
        view.finish_configuration(view.config.clone(), true);
        poll_inert(&mut view, &ctx, None, true);
        assert!(view.automatic_combat_on());
        crate::combat_input::emergency_stop();
        view.resume_at = Some(Instant::now() - Duration::from_secs(1));
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(!view.automatic_combat_on());
        assert!(!view.allow_inputs);
        assert!(!view.runtime.as_ref().unwrap().test_has_arm_request());
    }
    #[test]
    fn completed_target_replan_resumes_without_a_user_reset_and_stop_cancels_it() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        let ctx = egui::Context::default();
        view.finish_configuration(view.config.clone(), true);
        let original = observation(Instant::now());
        poll_inert(&mut view, &ctx, Some(&original), false);
        assert!(view.allow_inputs);
        view.runtime.as_ref().unwrap().test_publish(
            State::CoolingDown,
            "Target-selection confirmation timed out with a fresh empty target slot; cooling down before replanning",
        );
        poll_inert(&mut view, &ctx, Some(&original), false);
        assert!(view.automatic_combat_on());
        assert!(!view.allow_inputs);
        assert!(view.runtime.as_ref().unwrap().fault().is_none());
        view.resume_at = Some(Instant::now() - Duration::from_millis(1));
        poll_inert(&mut view, &ctx, Some(&original), false);
        assert!(!view.allow_inputs);
        let mut fresh = observation(Instant::now());
        fresh.sequence = original.sequence + 1;
        fresh.player.target_state = Some(Field {
            value: None,
            observed_at: fresh.capture_start,
        });
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        assert!(view.allow_inputs);
        assert!(view.runtime.as_ref().unwrap().test_has_arm_request());
        view.stop();
        view.resume_at = Some(Instant::now() - Duration::from_secs(1));
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        assert!(!view.automatic_combat_on());
        assert!(!view.runtime.as_ref().unwrap().test_has_arm_request());
    }
    #[test]
    fn executor_recovery_keeps_its_bounded_arm_attempt_alive_until_proven() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        let ctx = egui::Context::default();
        view.finish_configuration(view.config.clone(), true);
        let original = observation(Instant::now());
        poll_inert(&mut view, &ctx, Some(&original), false);
        view.runtime.as_ref().unwrap().test_publish(
            State::CoolingDown,
            "Native executor disconnected; recovering",
        );
        poll_inert(&mut view, &ctx, Some(&original), false);
        assert!(!view.allow_inputs);
        view.resume_at = Some(Instant::now() - Duration::from_millis(1));
        let mut fresh = observation(Instant::now());
        fresh.sequence = original.sequence + 1;
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        for reason in [
            "Starting recovery bridge",
            "Waiting for released inputs",
            "Recovery proven; waiting for a fresh capture",
        ] {
            view.runtime
                .as_ref()
                .unwrap()
                .test_publish(State::Disarmed, reason);
            poll_inert(&mut view, &ctx, Some(&fresh), false);
            assert!(view.allow_inputs);
            assert!(view.resume_at.is_none());
            assert!(view.automatic_combat_on());
        }
        view.runtime
            .as_ref()
            .unwrap()
            .test_publish(State::Armed, "Armed after recovery");
        poll_inert(&mut view, &ctx, Some(&fresh), false);
        assert!(view.was_armed);
        view.stop();
        assert!(!view.automatic_combat_on());
        assert!(!view.runtime.as_ref().unwrap().test_has_arm_request());
    }
    #[test]
    fn uncertain_result_stays_latched_across_recovery_updates_until_explicit_reset() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        let ctx = egui::Context::default();
        view.finish_configuration(view.config.clone(), true);
        view.runtime
            .as_ref()
            .unwrap()
            .test_publish(State::Blocked, "Native release unconfirmed");
        for _ in 0..3 {
            view.resume_at = Some(Instant::now() - Duration::from_secs(1));
            poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
            assert!(view.automatic_combat_on());
            assert!(!view.allow_inputs);
            assert_eq!(view.status.reason, "Native release unconfirmed");
            assert!(!view.runtime.as_ref().unwrap().test_has_arm_request());
        }
        view.stop();
        view.finish_configuration(view.config.clone(), true);
        assert!(view.runtime.as_ref().unwrap().fault().is_none());
        poll_inert(&mut view, &ctx, Some(&observation(Instant::now())), false);
        assert!(view.allow_inputs);
    }
    #[test]
    fn disconnected_preview_and_expired_start_cannot_grant_permission() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        let mut view = inert_experiment(Config::ability_test());
        view.inhibited = true;
        assert!(view.begin_experimental_session().is_ok());
        assert!(view.automatic_combat_on());
        assert!(!view.allow_inputs);
        view.inhibited = false;
        view.begin_experimental_session().unwrap();
        view.experimental_start = Some(Instant::now() - Duration::from_secs(1));
        poll_inert(
            &mut view,
            &egui::Context::default(),
            Some(&observation(Instant::now())),
            false,
        );
        assert!(!view.allow_inputs);
        assert!(view.experimental_start.is_none());
        let mut preview = CombatView::new(Config::ability_test(), false);
        assert!(preview.begin_experimental_session().is_err());
        assert!(!preview.experimental);
        assert!(!preview.allow_inputs);
    }
    #[test]
    fn experimental_start_rejects_unsupported_enabled_contracts_without_replacing_user_rules() {
        let _serial = crate::combat_input::LEASE_TEST.lock().unwrap();
        for case in 0..8 {
            let mut config = Config::ability_test();
            match case {
                0 => config.rules[0].action.kind = ActionKind::Ability(1),
                1 => config.rules[0].action.keys = vec!["3".into()],
                2 => {
                    config.rules[0].action.primitive = Primitive::Hold;
                    config.rules[0].action.duration_ms = 50;
                }
                3 => config.rules[0].action.contract_revision += 1,
                4 => config.rules[0].action.targeted = false,
                5 => config.rules[0].predicate = Predicate::Cue,
                6 => {
                    let mut duplicate = config.rules[0].clone();
                    duplicate.id = 3;
                    config.rules.push(duplicate);
                }
                _ => {
                    for rule in &mut config.rules {
                        rule.enabled = false;
                    }
                }
            }
            let expected = config.rules.clone();
            let mut view = inert_experiment(config);
            view.finish_configuration(view.config.clone(), true);
            assert_eq!(view.config.rules, expected);
            assert!(view.experimental_start.is_none(), "case {case}");
            assert!(!view.allow_inputs);
        }
        let mut config = Config::ability_test();
        config.rules.push(example_rule(3, ActionKind::Attack));
        assert!(experimental_rules_ready(&config).is_ok());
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
