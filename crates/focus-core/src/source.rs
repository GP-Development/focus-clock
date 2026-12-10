//! Time sources: the single gateway through which all time-dependent logic reads the clock.
//!
//! See ADR-0002. Production code uses [`SystemTimeSource`]; tests use [`ManualTimeSource`] so nothing
//! in the test suite ever depends on the real date or time.

use std::fmt::Debug;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use chrono::{DateTime, TimeDelta, Utc};

/// A source of wall-clock and monotonic time.
///
/// * [`now_utc`](TimeSource::now_utc) is the *wall clock*: it can jump (NTP, manual change, DST is
///   not involved because this is UTC) and is what the user sees.
/// * [`monotonic`](TimeSource::monotonic) never goes backwards and is unaffected by clock changes;
///   it is the correct basis for measuring elapsed time. Its origin is arbitrary but fixed per source.
pub trait TimeSource: Send + Sync + Debug {
    /// Current wall-clock time in UTC.
    fn now_utc(&self) -> DateTime<Utc>;
    /// Time elapsed on a monotonic clock since an arbitrary fixed origin.
    fn monotonic(&self) -> Duration;
}

/// The real system clock.
#[derive(Debug)]
pub struct SystemTimeSource {
    origin: Instant,
}

impl SystemTimeSource {
    /// Creates a source whose monotonic origin is "now".
    #[must_use]
    pub fn new() -> Self {
        Self {
            origin: Instant::now(),
        }
    }
}

impl Default for SystemTimeSource {
    fn default() -> Self {
        Self::new()
    }
}

impl TimeSource for SystemTimeSource {
    fn now_utc(&self) -> DateTime<Utc> {
        Utc::now()
    }

    fn monotonic(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// A fully controllable clock for deterministic tests.
#[derive(Debug)]
pub struct ManualTimeSource {
    state: Mutex<ManualState>,
}

#[derive(Debug, Clone, Copy)]
struct ManualState {
    utc: DateTime<Utc>,
    mono: Duration,
}

impl ManualTimeSource {
    /// Creates a manual clock reading `utc`, with the monotonic clock at zero.
    #[must_use]
    pub fn new(utc: DateTime<Utc>) -> Self {
        Self {
            state: Mutex::new(ManualState {
                utc,
                mono: Duration::ZERO,
            }),
        }
    }

    fn with_state<R>(&self, f: impl FnOnce(&mut ManualState) -> R) -> R {
        // A poisoned lock only means another test thread panicked; the data is still valid.
        let mut guard = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        f(&mut guard)
    }

    /// Simulates the wall clock being changed by the user or NTP: the monotonic clock does **not** move.
    pub fn set_utc(&self, utc: DateTime<Utc>) {
        self.with_state(|s| s.utc = utc);
    }

    /// Advances *both* clocks by `by`, as real time passing would.
    pub fn advance(&self, by: Duration) {
        self.with_state(|s| {
            s.mono += by;
            if let Ok(delta) = TimeDelta::from_std(by) {
                s.utc += delta;
            }
        });
    }
}

impl TimeSource for ManualTimeSource {
    fn now_utc(&self) -> DateTime<Utc> {
        self.with_state(|s| s.utc)
    }

    fn monotonic(&self) -> Duration {
        self.with_state(|s| s.mono)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn t0() -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 1, 1, 0, 0, 0).unwrap()
    }

    #[test]
    fn advance_moves_both_clocks() {
        let src = ManualTimeSource::new(t0());
        src.advance(Duration::from_millis(1500));
        assert_eq!(src.monotonic(), Duration::from_millis(1500));
        assert_eq!(src.now_utc(), t0() + TimeDelta::milliseconds(1500));
    }

    #[test]
    fn set_utc_does_not_move_monotonic() {
        let src = ManualTimeSource::new(t0());
        src.advance(Duration::from_secs(10));
        src.set_utc(t0() + TimeDelta::days(3));
        assert_eq!(src.monotonic(), Duration::from_secs(10));
        assert_eq!(src.now_utc(), t0() + TimeDelta::days(3));
    }

    #[test]
    fn system_monotonic_never_decreases() {
        let src = SystemTimeSource::new();
        let a = src.monotonic();
        let b = src.monotonic();
        assert!(b >= a);
    }
}
