//! Shared attempt limits for command producers. Waiting never queues a command.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const CAST_INTERVAL: Duration = Duration::from_secs(60);
const MOVEMENT_INTERVAL: Duration = Duration::from_millis(16);
const MIN_INTERVAL: Duration = Duration::from_millis(250);
const WINDOW: Duration = Duration::from_secs(5);
const WINDOW_ATTEMPTS: usize = 8;
const CONFLICT_BACKOFF: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct CommandBudget {
    attempts: VecDeque<Instant>,
    conflict: Option<Instant>,
    movement_after: Option<Instant>,
    cast_after: Option<Instant>,
}

impl CommandBudget {
    fn input_clear(&self, now: Instant) -> bool {
        self.conflict.is_none_or(|then| {
            now.checked_duration_since(then)
                .is_some_and(|age| age >= CONFLICT_BACKOFF)
        })
    }

    pub(crate) fn cast_ready(&self, now: Instant) -> bool {
        self.cast_after.is_none_or(|until| now >= until)
    }

    // One clock for every rule and slot. Measure from the reply so time
    // spent waiting for the helper cannot shorten the gap between skills.
    pub(crate) fn cast_finished(&mut self, now: Instant) {
        self.cast_after = Some(now + CAST_INTERVAL);
    }

    pub(crate) fn movement_ready(&self, now: Instant) -> bool {
        self.input_clear(now) && self.movement_after.is_none_or(|until| now >= until)
    }

    // Each step represents one frame. Pace from the reply so a slow bridge
    // never builds up a burst of overdue steps.
    pub(crate) fn movement_finished(&mut self, now: Instant, guarded: bool) {
        let delay = if guarded {
            MIN_INTERVAL
        } else {
            MOVEMENT_INTERVAL
        };
        self.movement_after = Some(now + delay);
    }

    pub(crate) fn ready(&self, now: Instant) -> bool {
        let elapsed = |then| now.checked_duration_since(then);
        if !self.input_clear(now) {
            return false;
        }
        if self
            .attempts
            .back()
            .is_some_and(|then| elapsed(*then).is_none_or(|age| age < MIN_INTERVAL))
        {
            return false;
        }
        self.attempts
            .iter()
            .filter(|then| elapsed(**then).is_none_or(|age| age < WINDOW))
            .count()
            < WINDOW_ATTEMPTS
    }

    /// Charge immediately before an attempt, including attempts that fail.
    pub(crate) fn charge(&mut self, now: Instant) {
        // A stale caller timestamp must never shorten a previously charged wait.
        let now = self
            .attempts
            .back()
            .copied()
            .map_or(now, |last| now.max(last));
        if self.attempts.len() == WINDOW_ATTEMPTS {
            self.attempts.pop_front();
        }
        self.attempts.push_back(now);
    }

    pub(crate) fn physical_conflict(&mut self, now: Instant) {
        self.conflict = Some(self.conflict.map_or(now, |last| now.max(last)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interval_boundary_and_idle_do_not_accumulate_credit() {
        let start = Instant::now();
        let mut budget = CommandBudget::default();
        assert!(budget.ready(start));
        budget.charge(start);
        assert!(!budget.ready(start + MIN_INTERVAL - Duration::from_nanos(1)));
        assert!(budget.ready(start + MIN_INTERVAL));
        let later = start + Duration::from_secs(60);
        assert!(budget.ready(later));
        budget.charge(later);
        assert!(!budget.ready(later));
    }

    #[test]
    fn casts_wait_a_full_minute_without_blocking_other_commands_or_banking_credit() {
        let start = Instant::now();
        let mut budget = CommandBudget::default();
        assert!(budget.cast_ready(start));
        budget.charge(start);
        let reply = start + Duration::from_millis(150);
        budget.cast_finished(reply);
        let other = start + Duration::from_secs(30);
        assert!(budget.ready(other));
        assert!(budget.movement_ready(other));
        budget.charge(other);
        let boundary = reply + Duration::from_secs(60);
        assert!(!budget.cast_ready(boundary - Duration::from_nanos(1)));
        assert!(budget.cast_ready(boundary));
        let later = boundary + Duration::from_secs(120);
        budget.cast_finished(later);
        assert!(!budget.cast_ready(later + Duration::from_secs(59)));
    }

    #[test]
    fn rolling_window_expires_each_attempt_independently() {
        let start = Instant::now();
        let mut budget = CommandBudget::default();
        for index in 0..WINDOW_ATTEMPTS {
            let now = start + MIN_INTERVAL * index as u32;
            assert!(budget.ready(now));
            budget.charge(now);
        }
        assert!(!budget.ready(start + WINDOW - Duration::from_nanos(1)));
        assert!(budget.ready(start + WINDOW));
        budget.charge(start + WINDOW);
        assert!(!budget.ready(start + WINDOW));
        assert!(budget.ready(start + WINDOW + MIN_INTERVAL));
    }

    #[test]
    fn movement_continues_through_a_full_window_without_consuming_commands() {
        let start = Instant::now();
        let mut budget = CommandBudget::default();
        for index in 0..WINDOW_ATTEMPTS {
            budget.charge(start + MIN_INTERVAL * index as u32);
        }
        for tick in 0..188 {
            let now = start + Duration::from_secs(2) + Duration::from_millis(16 * tick);
            assert!(!budget.ready(now));
            assert!(budget.movement_ready(now));
            budget.movement_finished(now, false);
            assert!(!budget.movement_ready(now + Duration::from_millis(15)));
        }
        assert!(budget.ready(start + WINDOW));
    }

    #[test]
    fn delayed_movement_replies_and_guards_restart_their_waits() {
        let mut budget = CommandBudget::default();
        let start = Instant::now();
        budget.movement_finished(start, false);
        let later = start + Duration::from_secs(1);
        assert!(budget.movement_ready(later));
        budget.movement_finished(later, true);
        assert!(budget.ready(later));
        assert!(!budget.movement_ready(later + Duration::from_millis(249)));
        assert!(budget.movement_ready(later + Duration::from_millis(250)));
    }

    #[test]
    fn conflicts_extend_backoff_without_resetting_attempts() {
        let start = Instant::now();
        let mut budget = CommandBudget::default();
        for index in 0..WINDOW_ATTEMPTS {
            budget.charge(start + MIN_INTERVAL * index as u32);
        }
        budget.physical_conflict(start + Duration::from_secs(1));
        budget.physical_conflict(start + Duration::from_secs(2));
        assert!(!budget.ready(start + Duration::from_secs(4)));
        assert!(budget.ready(start + WINDOW));
        budget.physical_conflict(start + WINDOW);
        assert!(!budget.ready(start + WINDOW + CONFLICT_BACKOFF - Duration::from_nanos(1)));
        assert!(budget.ready(start + WINDOW + CONFLICT_BACKOFF));
    }

    #[test]
    fn stale_timestamps_cannot_shorten_limits_and_storage_stays_bounded() {
        let start = Instant::now();
        let later = start + Duration::from_secs(10);
        let mut budget = CommandBudget::default();
        budget.charge(later);
        for _ in 0..100 {
            budget.charge(start);
        }
        budget.physical_conflict(later);
        budget.physical_conflict(start);
        assert_eq!(budget.attempts.len(), WINDOW_ATTEMPTS);
        assert!(!budget.ready(start));
        assert!(!budget.ready(later + CONFLICT_BACKOFF));
        assert!(budget.ready(later + WINDOW));
    }
}
