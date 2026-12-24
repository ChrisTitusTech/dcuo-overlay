//! Camp progress comes from observed positions, never from input acknowledgements.
use super::CAMP_RETRY;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct CampReturn {
    pub(super) heading: Heading,
    best: Option<(Instant, f64)>,
    last: Option<(Instant, f64)>,
    retry_after: Option<Instant>,
    retried: bool,
    held: bool,
    approaching: bool,
    submitted: bool,
}

const HEADING_ADJUST_COOLDOWN: Duration = Duration::from_secs(1);

/// A controller can face a different direction from the active movement
/// frame. Estimate the signed difference only from small, repeatable steps.
#[derive(Default)]
pub(super) struct Heading {
    pub(super) bias: i16,
    pending: Option<(Instant, [f64; 2])>,
    candidate: Option<f64>,
    last_adjust: Option<Instant>,
    frames: u8,
    probe: u8,
}

impl Heading {
    pub(super) fn acknowledge(&mut self, now: Instant, offset: [f64; 2]) {
        self.frames = self.frames.saturating_add(1);
        self.probe = self.probe.saturating_sub(1);
        // A later acknowledgement can overlap the next capture. Preserve
        // the first baseline so that capture can still measure progress.
        self.pending.get_or_insert((now, offset));
    }

    pub(super) fn interrupt(&mut self) {
        self.candidate = None;
        self.pending = None;
        self.frames = 0;
        self.probe = 0;
    }

    pub(super) fn observe(&mut self, capture: Instant, offset: [f64; 2]) -> bool {
        let Some((sent, [x, y])) = self.pending else {
            return false;
        };
        if capture <= sent {
            return false;
        }
        self.pending = None;
        let dx = x - offset[0];
        let dy = y - offset[1];
        let frames = std::mem::take(&mut self.frames);
        self.probe = 0;
        // Only use longer travel during sustained, confirmed inward motion.
        let sustained = frames >= 3 && offset[0].hypot(offset[1]) + 0.5 < x.hypot(y);
        let max_step = if sustained { 85.0 } else { 12.0 };
        if capture.duration_since(sent) > Duration::from_millis(500)
            || !(0.3..=max_step).contains(&dx.hypot(dy))
        {
            self.candidate = None;
            return false;
        }
        let error = (x * dy - y * dx).atan2(x * dx + y * dy);
        if !error.is_finite() || error.abs() < 20_f64.to_radians() {
            self.candidate = None;
            return false;
        }
        let Some(previous) = self.candidate.replace(error) else {
            return false;
        };
        // Circular agreement also handles opposite headings near +/- pi.
        if (error - previous).cos() < 15_f64.to_radians().cos() {
            return false;
        }
        if self
            .last_adjust
            .is_some_and(|last| capture.saturating_duration_since(last) < HEADING_ADJUST_COOLDOWN)
        {
            self.candidate = None;
            return false;
        }
        let mean = (previous.sin() + error.sin()).atan2(previous.cos() + error.cos());
        let units = (mean * 65536.0 / std::f64::consts::TAU).round() as i32;
        self.bias = self.bias.wrapping_add(units as i16);
        self.candidate = None;
        self.last_adjust = Some(capture);
        if !sustained {
            self.probe = 4;
        }
        true
    }
}

pub(super) const PATROL_STUCK_RADIUS: f64 = 25.0;
pub(super) const PATROL_STUCK_TIMEOUT: Duration = Duration::from_secs(30);
pub(super) const PATROL_REDIRECT_COOLDOWN: Duration = Duration::from_secs(5);
pub(super) const PATROL_MAX_CONSECUTIVE_STALLS: u8 = 3;
pub(super) const PATROL_STUCK_PAUSE: Duration = Duration::from_secs(60);
pub(super) const PATROL_MAX_HOLD_WITHOUT_ACTION: Duration = Duration::from_secs(30);
pub(super) const PATROL_HOLD_RESUME_COOLDOWN: Duration = Duration::from_secs(10);
pub(super) const EXIT_FLIGHT_SETTLE: Duration = Duration::from_millis(2500);
pub(super) const MAX_EXIT_FLIGHT_ATTEMPTS: u8 = 2;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum ExitFlightDecision {
    Send(u8),
    Wait,
    Exhausted { attempts: u8, first: bool },
}

/// Bounds retries of the `GBA_TOGGLESUPERMOVE` toggle so a delayed transition
/// cannot repeatedly flip flight mode back on.
#[derive(Default)]
pub(super) struct ExitFlightGuard {
    after: Option<Instant>,
    attempts: u8,
    logged_exhausted: bool,
}

impl ExitFlightGuard {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn decide(&mut self, now: Instant) -> ExitFlightDecision {
        if self.after.is_some_and(|until| now < until) {
            return ExitFlightDecision::Wait;
        }
        if self.attempts >= MAX_EXIT_FLIGHT_ATTEMPTS {
            let first = !self.logged_exhausted;
            self.logged_exhausted = true;
            return ExitFlightDecision::Exhausted {
                attempts: self.attempts,
                first,
            };
        }
        ExitFlightDecision::Send(self.attempts + 1)
    }

    pub(super) fn record_attempt(&mut self, now: Instant) {
        self.attempts = self.attempts.saturating_add(1);
        self.after = Some(now + EXIT_FLIGHT_SETTLE);
    }

    pub(super) fn refresh_settle(&mut self, now: Instant) {
        self.after = Some(now + EXIT_FLIGHT_SETTLE);
    }

    pub(super) fn rollback_guarded(&mut self) {
        self.attempts = self.attempts.saturating_sub(1);
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum HoldDecision {
    Hold { entered: bool },
    Release,
    Cooldown,
}

/// Bounds how long patrol will stand still for an in-range hostile monster
/// without any target-selection or cast progress (for example when LOS-blocked
/// or on an unreachable ledge).
#[derive(Default)]
pub(super) struct PatrolHoldGuard {
    last_progress: Option<Instant>,
    release_until: Option<Instant>,
}

impl PatrolHoldGuard {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn record_progress(&mut self, now: Instant) {
        self.release_until = None;
        if self.last_progress.is_some() {
            self.last_progress = Some(now);
        }
    }

    pub(super) fn observe_monster(&mut self, now: Instant, monster_in_range: bool) -> HoldDecision {
        if self.release_until.is_some_and(|until| now < until) {
            return HoldDecision::Cooldown;
        }
        self.release_until = None;
        if !monster_in_range {
            self.last_progress = None;
            return HoldDecision::Release;
        }
        let Some(last) = self.last_progress else {
            self.last_progress = Some(now);
            return HoldDecision::Hold { entered: true };
        };
        if now.saturating_duration_since(last) >= PATROL_MAX_HOLD_WITHOUT_ACTION {
            self.last_progress = None;
            self.release_until = Some(now + PATROL_HOLD_RESUME_COOLDOWN);
            return HoldDecision::Release;
        }
        HoldDecision::Hold { entered: false }
    }
}

#[derive(Default)]
pub(super) struct PatrolWatchdog {
    anchor: Option<(Instant, [f64; 3])>,
    redirect_after: Option<Instant>,
    redirect_anchor: Option<[f64; 3]>,
    consecutive_stalls: u8,
}

impl PatrolWatchdog {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    pub(super) fn pause(&mut self) {
        self.anchor = None;
    }

    pub(super) fn consecutive_stalls(&self) -> u8 {
        self.consecutive_stalls
    }

    /// Returns true while waiting out a redirect or stuck-pause cooldown.
    /// Moving beyond `PATROL_STUCK_RADIUS` clears the cooldown and stall count
    /// immediately (even after expiry) so manual movement or knockback starts
    /// a fresh stall sequence.
    pub(super) fn waiting_cooldown_at(&mut self, now: Instant, xyz: [f64; 3]) -> bool {
        if let Some(anchor) = self.redirect_anchor
            && xyz.iter().all(|v| v.is_finite())
            && (xyz[0] - anchor[0]).hypot(xyz[1] - anchor[1]) > PATROL_STUCK_RADIUS
        {
            self.anchor = Some((now, xyz));
            self.redirect_after = None;
            self.redirect_anchor = None;
            self.consecutive_stalls = 0;
            return false;
        }
        self.redirect_after.is_some_and(|until| now < until)
    }

    /// Records a stuck event at `xyz`. Returns true when repeated zero-progress
    /// stalls reach `PATROL_MAX_CONSECUTIVE_STALLS` and patrol should pause
    /// instead of flipping back and forth between waypoints.
    pub(super) fn record_redirect(&mut self, now: Instant, xyz: [f64; 3]) -> bool {
        self.anchor = None;
        self.redirect_anchor = xyz.iter().all(|v| v.is_finite()).then_some(xyz);
        self.consecutive_stalls = self.consecutive_stalls.saturating_add(1);
        let paused = self.consecutive_stalls >= PATROL_MAX_CONSECUTIVE_STALLS;
        let delay = if paused {
            PATROL_STUCK_PAUSE
        } else if self.consecutive_stalls == 1 {
            CAMP_RETRY
        } else {
            PATROL_REDIRECT_COOLDOWN
        };
        self.redirect_after = Some(now + delay);
        paused
    }

    /// Returns true once the player remains within `PATROL_STUCK_RADIUS`
    /// horizontally for at least `PATROL_STUCK_TIMEOUT`.
    pub(super) fn observe(&mut self, now: Instant, xyz: [f64; 3]) -> bool {
        if !xyz.iter().all(|v| v.is_finite()) {
            return false;
        }
        let Some((since, anchor)) = self.anchor else {
            self.anchor = Some((now, xyz));
            return false;
        };
        let moved = (xyz[0] - anchor[0]).hypot(xyz[1] - anchor[1]);
        if moved > PATROL_STUCK_RADIUS {
            self.anchor = Some((now, xyz));
            self.consecutive_stalls = 0;
            self.redirect_after = None;
            self.redirect_anchor = None;
            return false;
        }
        now.duration_since(since) >= PATROL_STUCK_TIMEOUT
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum Step {
    Move,
    Wait,
    Receding,
    Stalled,
    Hold,
}

impl CampReturn {
    pub(super) fn active(&self) -> bool {
        self.best.is_some()
    }

    // Each step is a single frame. Only continue across frames on the
    // same observation when the last position actually moved closer.
    pub(super) fn submitted(&mut self) {
        self.submitted = true;
    }

    /// Defer stall accounting when a movement attempt was blocked by a guard
    /// (gameplay lock, flight mode, input conflict) so unattempted wait time
    /// never burns the stall retry budget.
    pub(super) fn pause_stall(&mut self, now: Instant) {
        self.submitted = false;
        self.heading.interrupt();
        if let Some((_, best)) = self.best {
            self.best = Some((now, best));
        }
    }

    pub(super) fn observe(&mut self, capture: Instant, distance: f64, now: Instant) -> Step {
        let (since, best) = *self.best.get_or_insert((now, distance));
        if let Some((last, previous)) = self.last {
            if capture < last {
                return Step::Wait;
            }
            if capture == last {
                return if self.held
                    || self.retry_after.is_some()
                    || (self.submitted && !self.approaching && self.heading.probe == 0)
                {
                    Step::Wait
                } else {
                    Step::Move
                };
            }
            // One movement frame can advance only 1-2 units. Keep the
            // larger five-unit threshold for stall accounting, not startup.
            self.approaching = self.submitted && distance + 0.5 < previous;
            self.submitted = false;
            // Do not counter a knockback or keep pushing in the wrong direction.
            // Require a new position after the outward motion has settled.
            if distance > previous + 5.0 {
                self.last = Some((capture, distance));
                let first = self.retry_after.is_none() && !self.held;
                self.retry_after = Some(now + CAMP_RETRY);
                return if first { Step::Receding } else { Step::Wait };
            }
        }
        self.last = Some((capture, distance));
        if self.retry_after.is_some_and(|until| capture < until) {
            return Step::Wait;
        }
        if self.retry_after.take().is_some() && !self.held {
            self.best = Some((now, distance));
        } else if distance + 5.0 < best {
            self.best = Some((now, distance));
            self.retried = false;
            self.held = false;
        } else if self.held {
            return Step::Wait;
        } else if now.duration_since(since) >= Duration::from_secs(5) {
            if self.retried {
                self.held = true;
                return Step::Hold;
            }
            self.retried = true;
            self.retry_after = Some(now + CAMP_RETRY);
            return Step::Stalled;
        }
        Step::Move
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn two_consistent_steps_correct_the_heading_in_all_quadrants() {
        use crate::native_game::movement::{Steering, steer_toward};
        for rotation in [-32768, -24576, -16384, -8192, 0, 8192, 16384, 24576, 32767] {
            let mut h = Heading::default();
            let mut offset = [294.0_f64, -45.0];
            let mut t = Instant::now();
            for step in 0..3 {
                let Steering::Move {
                    forward, strafe, ..
                } = steer_toward(
                    [0.; 3],
                    i32::from(h.bias),
                    [offset[0] as f32, offset[1] as f32, 0.],
                    35.,
                )
                .unwrap()
                else {
                    panic!("unexpected arrival")
                };
                let (s, c) = (f64::from(rotation) * std::f64::consts::TAU / 65536.).sin_cos();
                let (a, b) = (f64::from(forward), f64::from(strafe));
                let before = offset[0].hypot(offset[1]);
                h.acknowledge(t, offset);
                offset[0] -= c * a - s * b;
                offset[1] -= s * a + c * b;
                t += Duration::from_millis(250);
                h.observe(t, offset);
                if step == 0 {
                    assert_eq!(h.bias, 0);
                }
                if step == 2 {
                    assert!(offset[0].hypot(offset[1]) < before - 0.99, "{rotation}");
                }
            }
        }
    }

    #[test]
    fn corrected_start_is_bounded_even_if_the_position_does_not_change() {
        let mut progress = CampReturn::default();
        let mut t = Instant::now();
        for distance in [400., 401.] {
            assert_eq!(progress.observe(t, distance, t), Step::Move);
            progress.submitted();
            progress.heading.acknowledge(t, [distance, 0.]);
            t += Duration::from_millis(250);
            progress.heading.observe(t, [distance + 1., 0.]);
        }
        for _ in 0..4 {
            assert_eq!(progress.observe(t, 402., t), Step::Move);
            progress.submitted();
            progress.heading.acknowledge(t, [402., 0.]);
        }
        assert_eq!(progress.observe(t, 402., t), Step::Wait);
        t += Duration::from_millis(250);
        assert!(!progress.heading.observe(t, [402., 0.]));
        assert_eq!(progress.observe(t, 402., t), Step::Move);
        progress.submitted();
        assert_eq!(progress.observe(t, 402., t), Step::Wait);
    }

    #[test]
    fn sustained_inward_arc_corrects_despite_a_late_acknowledgement() {
        let mut h = Heading::default();
        let mut t = Instant::now();
        let mut offset = [600., 0.];
        for expected in [false, true] {
            for ms in [20, 70, 150, 260] {
                h.acknowledge(t + Duration::from_millis(ms), offset);
            }
            t += Duration::from_millis(250);
            offset[0] -= 30.;
            offset[1] -= 52.;
            assert_eq!(h.observe(t, offset), expected);
        }
        assert!((10500..12500).contains(&h.bias));
        assert_eq!(h.probe, 0);
    }

    #[test]
    fn heading_adjust_respects_cooldown_against_oscillation() {
        let mut h = Heading::default();
        let mut t = Instant::now();
        let mut offset = [600., 0.];
        for step in 0..4 {
            for ms in [20, 70, 150, 260] {
                h.acknowledge(t + Duration::from_millis(ms), offset);
            }
            t += Duration::from_millis(250);
            offset[0] -= 30.;
            offset[1] -= 52.;
            let adjusted = h.observe(t, offset);
            assert_eq!(adjusted, step == 1);
        }
        let bias_after_first = h.bias;
        t += HEADING_ADJUST_COOLDOWN;
        offset = [600., 0.];
        for expected in [false, true] {
            for ms in [20, 70, 150, 260] {
                h.acknowledge(t + Duration::from_millis(ms), offset);
            }
            t += Duration::from_millis(250);
            offset[0] -= 30.;
            offset[1] -= 52.;
            assert_eq!(h.observe(t, offset), expected);
        }
        assert_ne!(h.bias, bias_after_first);
    }

    #[test]
    fn knockback_stale_or_interrupted_motion_cannot_teach_a_heading() {
        let t = Instant::now();
        let mut h = Heading::default();
        for (ms, delta) in [(250, 1.), (250, 90.), (250, 1.), (600, 1.), (250, 1.)] {
            h.acknowledge(t, [200., 0.]);
            assert!(!h.observe(t + Duration::from_millis(ms), [200. + delta, 0.]));
        }
        h.interrupt();
        h.acknowledge(t, [200., 0.]);
        assert!(!h.observe(t + Duration::from_millis(250), [201., 0.]));
        assert_eq!(h.bias, 0);
    }

    #[test]
    fn outward_trace_waits_for_a_new_settled_capture_without_a_burst() {
        let mut progress = CampReturn::default();
        let start = Instant::now();
        let mut moves = 0;
        for (ms, distance) in [
            (0, 128.),
            (297, 223.),
            (843, 281.),
            (915, 350.),
            (1176, 368.),
        ] {
            let capture = start + Duration::from_millis(ms);
            for tick in 0..20 {
                let step =
                    progress.observe(capture, distance, capture + Duration::from_millis(tick));
                if step == Step::Move {
                    moves += 1;
                    progress.submitted();
                }
            }
        }
        assert_eq!(moves, 1); // Only the original position was eligible.
        let last = start + Duration::from_millis(1176);
        assert_eq!(progress.observe(last, 368., last + CAMP_RETRY), Step::Wait);
        assert_eq!(
            progress.observe(last + CAMP_RETRY, 368., last + CAMP_RETRY),
            Step::Move
        );
    }

    #[test]
    fn only_confirmed_progress_allows_multiple_frames_on_one_capture() {
        let mut progress = CampReturn::default();
        let start = Instant::now();
        for (ms, distance, repeat) in [
            (0, 200., Step::Wait),
            (250, 160., Step::Move),
            (500, 160., Step::Wait),
        ] {
            let now = start + Duration::from_millis(ms);
            assert_eq!(progress.observe(now, distance, now), Step::Move);
            progress.submitted();
            assert_eq!(
                progress.observe(now, distance, now + Duration::from_millis(20)),
                repeat
            );
        }
    }

    #[test]
    fn a_small_confirmed_step_can_start_a_return_after_knockback() {
        let mut progress = CampReturn::default();
        let start = Instant::now();
        for (ms, distance, expected) in [
            (0, 126., Step::Move),
            (250, 350., Step::Receding),
            (500, 407., Step::Wait),
            (800, 407., Step::Move),
            (1050, 405.8, Step::Move),
        ] {
            let now = start + Duration::from_millis(ms);
            let step = progress.observe(now, distance, now);
            assert_eq!(step, expected);
            if step == Step::Move {
                progress.submitted();
            }
        }
        let capture = start + Duration::from_millis(1050);
        assert_eq!(
            progress.observe(capture, 405.8, capture + Duration::from_millis(20)),
            Step::Move
        );
    }

    #[test]
    fn a_blocked_return_gets_one_retry_then_requires_actual_progress() {
        let mut progress = CampReturn::default();
        let start = Instant::now();
        let mut at = |ms, distance| {
            let now = start + Duration::from_millis(ms);
            progress.observe(now, distance, now)
        };
        assert_eq!(at(0, 180.), Step::Move);
        assert_eq!(at(5000, 181.), Step::Stalled);
        assert_eq!(at(5249, 180.), Step::Wait);
        assert_eq!(at(5250, 180.), Step::Move);
        assert_eq!(at(10250, 180.), Step::Hold);
        assert_eq!(at(30000, 179.), Step::Wait);
        assert_eq!(at(31000, 168.), Step::Move);
        assert!(progress.active());
    }

    #[test]
    fn guard_pause_preserves_distance_without_burning_stall_timer() {
        let mut progress = CampReturn::default();
        let start = Instant::now();
        assert_eq!(progress.observe(start, 400., start), Step::Move);
        progress.submitted();
        // Simulated 80s gameplay lock refreshed by guard replies.
        for sec in (4..=80).step_by(4) {
            progress.pause_stall(start + Duration::from_secs(sec));
        }
        let unlocked = start + Duration::from_secs(82);
        assert_eq!(progress.observe(unlocked, 400., unlocked), Step::Move);
        let later = unlocked + Duration::from_secs(5);
        assert_eq!(progress.observe(later, 400., later), Step::Stalled);
    }

    #[test]
    fn patrol_watchdog_detects_stationary_loop_and_backs_off_repeated_stalls() {
        let mut dog = PatrolWatchdog::default();
        let start = Instant::now();
        assert!(!dog.observe(start, [0., 0., 0.]));
        assert!(!dog.observe(start + Duration::from_secs(29), [10., 10., 0.]));
        assert!(dog.observe(start + Duration::from_secs(30), [10., 10., 0.]));

        // First redirect uses short CAMP_RETRY cooldown.
        let t1 = start + Duration::from_secs(30);
        assert!(!dog.record_redirect(t1, [10., 10., 0.]));
        assert!(dog.waiting_cooldown_at(t1 + Duration::from_millis(200), [10., 10., 0.]));
        assert!(!dog.waiting_cooldown_at(t1 + CAMP_RETRY, [10., 10., 0.]));

        // Second consecutive stall uses longer PATROL_REDIRECT_COOLDOWN.
        let t2 = t1 + Duration::from_secs(10);
        assert!(!dog.record_redirect(t2, [10., 10., 0.]));
        assert!(dog.waiting_cooldown_at(t2 + Duration::from_secs(4), [10., 10., 0.]));
        assert!(!dog.waiting_cooldown_at(t2 + PATROL_REDIRECT_COOLDOWN, [10., 10., 0.]));

        // Third consecutive stall enters extended PATROL_STUCK_PAUSE.
        let t3 = t2 + Duration::from_secs(10);
        assert!(dog.record_redirect(t3, [10., 10., 0.]));
        assert_eq!(dog.consecutive_stalls(), PATROL_MAX_CONSECUTIVE_STALLS);
        assert!(dog.waiting_cooldown_at(t3 + Duration::from_secs(30), [10., 10., 0.]));
        assert!(!dog.waiting_cooldown_at(t3 + PATROL_STUCK_PAUSE, [10., 10., 0.]));

        // Actual movement clears the pause and stall counter immediately.
        let t4 = t3 + Duration::from_secs(5);
        assert!(dog.record_redirect(t4, [10., 10., 0.]));
        assert!(dog.waiting_cooldown_at(t4 + Duration::from_secs(1), [12., 10., 0.]));
        assert!(!dog.waiting_cooldown_at(t4 + Duration::from_secs(1), [100., 0., 0.]));
        assert_eq!(dog.consecutive_stalls(), 0);

        // Movement first observed after cooldown expiry still clears old stalls.
        let t5 = t4 + Duration::from_secs(10);
        assert!(!dog.record_redirect(t5, [100., 0., 0.]));
        assert!(!dog.waiting_cooldown_at(t5 + PATROL_REDIRECT_COOLDOWN, [180., 0., 0.]));
        assert_eq!(dog.consecutive_stalls(), 0);
    }

    #[test]
    fn patrol_hold_guard_releases_idle_hold_and_refreshes_on_progress() {
        let mut hold = PatrolHoldGuard::default();
        let t0 = Instant::now();
        assert_eq!(hold.observe_monster(t0, false), HoldDecision::Release);
        assert_eq!(
            hold.observe_monster(t0, true),
            HoldDecision::Hold { entered: true }
        );
        // Active combat progress keeps resetting the hold timer.
        let t1 = t0 + Duration::from_secs(20);
        hold.record_progress(t1);
        assert_eq!(
            hold.observe_monster(t1 + Duration::from_secs(20), true),
            HoldDecision::Hold { entered: false }
        );
        // No progress for PATROL_MAX_HOLD_WITHOUT_ACTION releases patrol for cooldown.
        let t_release = t1 + PATROL_MAX_HOLD_WITHOUT_ACTION;
        assert_eq!(hold.observe_monster(t_release, true), HoldDecision::Release);
        assert_eq!(
            hold.observe_monster(t_release + Duration::from_secs(5), true),
            HoldDecision::Cooldown
        );
        assert_eq!(
            hold.observe_monster(t_release + PATROL_HOLD_RESUME_COOLDOWN, true),
            HoldDecision::Hold { entered: true }
        );
        // Combat progress during cooldown clears cooldown early.
        let t_again = t_release + PATROL_HOLD_RESUME_COOLDOWN + PATROL_MAX_HOLD_WITHOUT_ACTION;
        assert_eq!(hold.observe_monster(t_again, true), HoldDecision::Release);
        hold.record_progress(t_again + Duration::from_secs(1));
        assert_eq!(
            hold.observe_monster(t_again + Duration::from_secs(1), true),
            HoldDecision::Hold { entered: true }
        );
    }

    #[test]
    fn exit_flight_guard_waits_for_settle_caps_toggles_and_resets() {
        let mut guard = ExitFlightGuard::default();
        let t0 = Instant::now();
        assert_eq!(guard.decide(t0), ExitFlightDecision::Send(1));
        guard.record_attempt(t0);
        // Simulate a slow acknowledgement arriving after 3s; settle restarts from return time.
        let slow_return = t0 + Duration::from_secs(3);
        guard.refresh_settle(slow_return);
        assert_eq!(
            guard.decide(slow_return + Duration::from_millis(1500)),
            ExitFlightDecision::Wait
        );
        assert_eq!(
            guard.decide(slow_return + EXIT_FLIGHT_SETTLE),
            ExitFlightDecision::Send(2)
        );
        guard.record_attempt(slow_return + EXIT_FLIGHT_SETTLE);
        guard.rollback_guarded();
        assert_eq!(
            guard.decide(slow_return + EXIT_FLIGHT_SETTLE + Duration::from_secs(1)),
            ExitFlightDecision::Wait
        );
        assert_eq!(
            guard.decide(slow_return + EXIT_FLIGHT_SETTLE * 2),
            ExitFlightDecision::Send(2)
        );
        guard.record_attempt(slow_return + EXIT_FLIGHT_SETTLE * 2);
        assert_eq!(
            guard.decide(slow_return + EXIT_FLIGHT_SETTLE * 3),
            ExitFlightDecision::Exhausted {
                attempts: MAX_EXIT_FLIGHT_ATTEMPTS,
                first: true,
            }
        );
        assert_eq!(
            guard.decide(slow_return + EXIT_FLIGHT_SETTLE * 4),
            ExitFlightDecision::Exhausted {
                attempts: MAX_EXIT_FLIGHT_ATTEMPTS,
                first: false,
            }
        );
        guard.reset();
        assert_eq!(
            guard.decide(slow_return + EXIT_FLIGHT_SETTLE * 4),
            ExitFlightDecision::Send(1)
        );
    }
}
