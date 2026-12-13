//! Monotonic millisecond clock.
//!
//! Core takes the timestamp as a parameter everywhere, so it stays pure and
//! testable; only the host needs this helper.

use std::time::Instant;

#[derive(Clone, Copy, Debug)]
pub struct MonotonicClock {
    start: Instant,
}

impl Default for MonotonicClock {
    fn default() -> Self {
        Self::new()
    }
}

impl MonotonicClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
        }
    }
    pub fn now_ms(&self) -> u64 {
        self.start.elapsed().as_millis() as u64
    }
}

/// `now - start` in milliseconds, saturating at zero.
#[inline]
pub fn elapsed_ms(now: u64, start: u64) -> u64 {
    now.saturating_sub(start)
}
