//! Counts kept by the audio callback, to show dropouts after the fact.

use std::fmt;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::time::Duration;

/// A buffer asked for this long after the one before is probably audible.
const LATE: Duration = Duration::from_millis(100);

#[derive(Default)]
pub struct Health {
    frames: AtomicU64,
    longest_gap_ms: AtomicU32,
    late: AtomicU32,
    glitches: AtomicU32,
}

impl Health {
    /// Records one buffer, and the time since the one before. The first second
    /// is left out of the gaps, while the device settles.
    pub fn buffer(&self, frames: u64, gap: Option<Duration>, rate: u32) {
        let before = self.frames.fetch_add(frames, Relaxed);
        if let Some(gap) = gap
            && before >= u64::from(rate)
        {
            let ms = gap.as_millis().min(u32::MAX.into()) as u32;
            self.longest_gap_ms.fetch_max(ms, Relaxed);
            if gap >= LATE {
                self.late.fetch_add(1, Relaxed);
            }
        }
    }

    pub fn glitch(&self) {
        self.glitches.fetch_add(1, Relaxed);
    }

    pub fn report(&self, rate: u32, elapsed: Duration) -> Report {
        Report {
            audio: Duration::from_secs(self.frames.load(Relaxed) / u64::from(rate.max(1))),
            elapsed,
            longest_gap: Duration::from_millis(self.longest_gap_ms.load(Relaxed).into()),
            late: self.late.load(Relaxed),
            glitches: self.glitches.load(Relaxed),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Report {
    pub audio: Duration,
    pub elapsed: Duration,
    pub longest_gap: Duration,
    pub late: u32,
    pub glitches: u32,
}

impl fmt::Display for Report {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "audio {} s in {} s, longest gap {} ms, late buffers {}, glitches {}",
            self.audio.as_secs(),
            self.elapsed.as_secs(),
            self.longest_gap.as_millis(),
            self.late,
            self.glitches
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_buffers_count_once_the_stream_has_settled() {
        let ms = Duration::from_millis;
        let health = Health::default();
        health.buffer(48000, None, 48000);
        health.buffer(480, Some(ms(10)), 48000);
        health.buffer(480, Some(ms(250)), 48000);
        health.glitch();
        assert_eq!(
            health.report(48000, ms(1400)).to_string(),
            "audio 1 s in 1 s, longest gap 250 ms, late buffers 1, glitches 1"
        );
    }

    #[test]
    fn a_slow_first_second_is_ignored() {
        let health = Health::default();
        health.buffer(480, Some(Duration::from_millis(300)), 48000);
        assert_eq!(health.report(48000, Duration::ZERO).late, 0);
    }
}
