//! Injectable clock for deterministic tests of interval logging.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Abstraction over wall/monotonic time so tests can advance the clock instantly.
pub trait Clock: Send + Sync {
    /// Monotonic instant suitable for interval checks.
    fn now(&self) -> Instant;
    /// Wall-clock seconds since UNIX epoch (for log timestamps).
    fn unix_secs(&self) -> u64;
}

/// Real system clock.
#[derive(Debug, Default, Clone)]
pub struct InstantClock;

impl Clock for InstantClock {
    fn now(&self) -> Instant {
        Instant::now()
    }

    fn unix_secs(&self) -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0)
    }
}

/// Manual clock that tests can advance without sleeping.
#[derive(Debug)]
pub struct ManualClock {
    start: Instant,
    offset_ms: AtomicU64,
    unix_base: AtomicU64,
}

impl ManualClock {
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            offset_ms: AtomicU64::new(0),
            unix_base: AtomicU64::new(
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(1_700_000_000),
            ),
        }
    }

    pub fn advance(&self, duration: Duration) {
        let ms = duration.as_millis() as u64;
        self.offset_ms.fetch_add(ms, Ordering::SeqCst);
        self.unix_base
            .fetch_add(duration.as_secs(), Ordering::SeqCst);
    }

    pub fn set_unix_secs(&self, secs: u64) {
        self.unix_base.store(secs, Ordering::SeqCst);
    }
}

impl Default for ManualClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        self.start + Duration::from_millis(self.offset_ms.load(Ordering::SeqCst))
    }

    fn unix_secs(&self) -> u64 {
        self.unix_base.load(Ordering::SeqCst)
    }
}

/// Shared clock handle.
pub type SharedClock = Arc<dyn Clock>;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn manual_clock_advances() {
        let clock = ManualClock::new();
        let t0 = clock.now();
        clock.advance(Duration::from_secs(1800));
        let t1 = clock.now();
        assert!(t1.duration_since(t0) >= Duration::from_secs(1800));
    }
}
