//! Time sources: the single gateway through which all time-dependent logic reads the clock.
//!
//! See ADR-0002. Production code uses [`SystemTimeSource`]; tests use [`ManualTimeSource`] so nothing
//! in the test suite ever depends on the real date or time.

use std::fmt::Debug;
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use jiff::Timestamp;

/// A source of wall-clock and monotonic time.
///
/// * [`now_utc`](TimeSource::now_utc) is the *wall clock*: it can jump (NTP, manual change, DST is
///   not involved because this is UTC) and is what the user sees.
/// * [`monotonic`](TimeSource::monotonic) never goes backwards and is unaffected by clock changes;
///   it is the correct basis for measuring elapsed time. Its origin is arbitrary but fixed per source.
pub trait TimeSource: Send + Sync + Debug {
    /// Current wall-clock time in UTC.
    fn now_utc(&self) -> Timestamp;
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
    fn now_utc(&self) -> Timestamp {
        system_now()
    }

    fn monotonic(&self) -> Duration {
        self.origin.elapsed()
    }
}

/// The system wall clock as a [`Timestamp`], **without panicking**.
///
/// `Timestamp::now()` panics when the OS clock holds a value outside jiff's range (years ±9999). A user (or a
/// broken RTC) can set the clock that far, and a clock app must keep running, so out-of-range values saturate
/// to the nearest representable instant instead.
fn system_now() -> Timestamp {
    let now = SystemTime::now();
    Timestamp::try_from(now).unwrap_or(if now >= UNIX_EPOCH {
        Timestamp::MAX
    } else {
        Timestamp::MIN
    })
}

/// A fully controllable clock for deterministic tests.
#[derive(Debug)]
pub struct ManualTimeSource {
    state: Mutex<ManualState>,
}

#[derive(Debug, Clone, Copy)]
struct ManualState {
    utc: Timestamp,
    mono: Duration,
}

impl ManualTimeSource {
    /// Creates a manual clock reading `utc`, with the monotonic clock at zero.
    #[must_use]
    pub fn new(utc: Timestamp) -> Self {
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
    pub fn set_utc(&self, utc: Timestamp) {
        self.with_state(|s| s.utc = utc);
    }

    /// Advances *both* clocks by `by`, as real time passing would.
    pub fn advance(&self, by: Duration) {
        self.with_state(|s| {
            s.mono += by;
            // On overflow the wall clock simply stays put (the monotonic clock has still advanced).
            if let Ok(next) = s.utc.checked_add(by) {
                s.utc = next;
            }
        });
    }
}

impl TimeSource for ManualTimeSource {
    fn now_utc(&self) -> Timestamp {
        self.with_state(|s| s.utc)
    }

    fn monotonic(&self) -> Duration {
        self.with_state(|s| s.mono)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::SignedDuration;

    fn t0() -> Timestamp {
        "2026-01-01T00:00:00Z".parse().unwrap()
    }

    #[test]
    fn advance_moves_both_clocks() {
        let src = ManualTimeSource::new(t0());
        src.advance(Duration::from_millis(1500));
        assert_eq!(src.monotonic(), Duration::from_millis(1500));
        assert_eq!(
            src.now_utc(),
            t0().checked_add(SignedDuration::from_millis(1500)).unwrap()
        );
    }

    #[test]
    fn set_utc_does_not_move_monotonic() {
        let src = ManualTimeSource::new(t0());
        src.advance(Duration::from_secs(10));
        src.set_utc(t0().checked_add(SignedDuration::from_hours(72)).unwrap());
        assert_eq!(src.monotonic(), Duration::from_secs(10));
        assert_eq!(
            src.now_utc(),
            t0().checked_add(SignedDuration::from_hours(72)).unwrap()
        );
    }

    #[test]
    fn advance_past_the_representable_range_does_not_panic() {
        let src = ManualTimeSource::new(Timestamp::MAX);
        src.advance(Duration::from_secs(1));
        assert_eq!(src.now_utc(), Timestamp::MAX);
        assert_eq!(src.monotonic(), Duration::from_secs(1));
    }

    #[test]
    fn system_wall_clock_is_after_2020_and_does_not_panic() {
        let now = SystemTimeSource::new().now_utc();
        assert!(now > "2020-01-01T00:00:00Z".parse::<Timestamp>().unwrap());
    }

    #[test]
    fn system_monotonic_never_decreases() {
        let src = SystemTimeSource::new();
        let a = src.monotonic();
        let b = src.monotonic();
        assert!(b >= a);
    }
}
