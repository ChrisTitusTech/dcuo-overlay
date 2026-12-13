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

/// A controller can face a different direction from the active movement
/// frame. Estimate the signed difference only from small, repeatable steps.
#[derive(Default)]
pub(super) struct Heading {
    pub(super) bias: i16,
    pending: Option<(Instant, [f64; 2])>,
    candidate: Option<f64>,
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
        let mean = (previous.sin() + error.sin()).atan2(previous.cos() + error.cos());
        let units = (mean * 65536.0 / std::f64::consts::TAU).round() as i32;
        self.bias = self.bias.wrapping_add(units as i16);
        self.candidate = None;
        if !sustained {
            self.probe = 4;
        }
        true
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
}
