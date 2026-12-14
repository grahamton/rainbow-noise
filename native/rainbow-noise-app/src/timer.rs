//! Sleep timer bookkeeping by wall clock. The audio callback does its own
//! frame-accurate countdown; this holds the selection and survives pauses.

use std::time::{Duration, Instant};

/// The choices offered in the interface. Zero is off.
pub const TIMER_MINUTES: [u64; 5] = [0, 15, 30, 60, 90];

#[derive(Clone, Copy, Debug, Default)]
pub struct SleepTimer {
    length: Duration,
    deadline: Option<Instant>,
}

impl SleepTimer {
    /// The selected length, zero when off.
    pub fn length(&self) -> Duration {
        self.length
    }

    /// Selects a length. In a session that is playing or paused, the countdown
    /// restarts from `now`.
    pub fn set(&mut self, length: Duration, now: Instant, in_session: bool) {
        self.length = length;
        self.deadline = (in_session && !length.is_zero()).then(|| now + length);
    }

    /// Begins counting if a length is selected. A countdown already under way,
    /// as when resuming from a pause, is left alone.
    pub fn start(&mut self, now: Instant) {
        if self.deadline.is_none() && !self.length.is_zero() {
            self.deadline = Some(now + self.length);
        }
    }

    /// Ends the countdown and keeps the selection for next time.
    pub fn clear(&mut self) {
        self.deadline = None;
    }

    pub fn remaining(&self, now: Instant) -> Option<Duration> {
        self.deadline.map(|d| d.saturating_duration_since(now))
    }

    /// True once the deadline has been passed by at least `grace`.
    pub fn overdue(&self, now: Instant, grace: Duration) -> bool {
        self.deadline.is_some_and(|d| now >= d + grace)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MINUTE: Duration = Duration::from_secs(60);

    #[test]
    fn selection_while_stopped_counts_only_from_start() {
        let now = Instant::now();
        let mut timer = SleepTimer::default();
        timer.set(15 * MINUTE, now, false);
        assert_eq!(timer.remaining(now), None);
        timer.start(now + MINUTE);
        assert_eq!(timer.remaining(now + MINUTE), Some(15 * MINUTE));
    }

    #[test]
    fn time_spent_paused_still_counts() {
        let now = Instant::now();
        let mut timer = SleepTimer::default();
        timer.set(15 * MINUTE, now, false);
        timer.start(now);
        timer.start(now + 10 * MINUTE);
        assert_eq!(timer.remaining(now + 10 * MINUTE), Some(5 * MINUTE));
        assert!(!timer.overdue(now + 14 * MINUTE, Duration::ZERO));
        assert!(timer.overdue(now + 15 * MINUTE, Duration::ZERO));
    }

    #[test]
    fn changing_it_in_a_session_rearms_and_off_clears() {
        let now = Instant::now();
        let mut timer = SleepTimer::default();
        timer.set(15 * MINUTE, now, true);
        timer.set(30 * MINUTE, now + MINUTE, true);
        assert_eq!(timer.remaining(now + MINUTE), Some(30 * MINUTE));
        timer.set(Duration::ZERO, now + MINUTE, true);
        assert_eq!(timer.remaining(now + MINUTE), None);
    }

    #[test]
    fn clearing_keeps_the_selection_for_a_full_restart() {
        let now = Instant::now();
        let mut timer = SleepTimer::default();
        timer.set(15 * MINUTE, now, true);
        timer.clear();
        assert_eq!(timer.length(), 15 * MINUTE);
        timer.start(now + 5 * MINUTE);
        assert_eq!(timer.remaining(now + 5 * MINUTE), Some(15 * MINUTE));
    }
}
