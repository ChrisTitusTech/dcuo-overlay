//! Shared attempt limits for command producers. Waiting never queues a command.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

const MIN_INTERVAL: Duration = Duration::from_millis(250);
const WINDOW: Duration = Duration::from_secs(5);
const WINDOW_ATTEMPTS: usize = 8;
const CONFLICT_BACKOFF: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(crate) struct CommandBudget {
    attempts: VecDeque<Instant>,
    conflict: Option<Instant>,
}

impl CommandBudget {
    pub(crate) fn ready(&self, now: Instant) -> bool {
        let elapsed = |then| now.checked_duration_since(then);
        if self
            .conflict
            .is_some_and(|then| elapsed(then).is_none_or(|age| age < CONFLICT_BACKOFF))
        {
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
