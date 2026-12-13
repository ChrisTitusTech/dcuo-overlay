//! Camp progress comes from observed positions, never from input acknowledgements.
use super::CAMP_RETRY;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct CampReturn {
    best: Option<(Instant, f64)>,
    last: Option<(Instant, f64)>,
    retry_after: Option<Instant>,
    retried: bool,
    held: bool,
    approaching: bool,
    submitted: bool,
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
                    || (self.submitted && !self.approaching)
                {
                    Step::Wait
                } else {
                    Step::Move
                };
            }
            self.submitted = false;
            self.approaching = distance + 5.0 < previous;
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
