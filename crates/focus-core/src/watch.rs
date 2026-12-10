//! Wall-clock discontinuity detection.
//!
//! The wall clock ([`TimeSource::now_utc`](crate::TimeSource::now_utc)) can jump: NTP corrections, a manual
//! change, or resuming from sleep. The monotonic clock cannot. Comparing how far each moved between two
//! observations exposes a jump without any OS-specific API, so this works (and is tested) on every platform.
//!
//! On Windows the monotonic clock does not advance during sleep while the wall clock does, so resume-from-sleep
//! shows up here as a *forward* jump of the sleep length. Native power/time-change notifications are a possible
//! later refinement (they would add `unsafe` FFI in `focus-platform`; see ADR-0007).

use std::time::Duration;

use jiff::Timestamp;

/// Differences smaller than this are ordinary scheduling noise, not a jump.
pub const JUMP_THRESHOLD: Duration = Duration::from_secs(2);

/// Direction of a wall-clock jump.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JumpKind {
    /// The wall clock moved *later* than elapsed monotonic time explains (clock set forward, or the PC slept).
    Forward,
    /// The wall clock moved *earlier* than expected (clock set back).
    Backward,
}

/// A detected discontinuity.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ClockJump {
    /// Direction.
    pub kind: JumpKind,
    /// Size of the discontinuity (always positive).
    pub magnitude: Duration,
}

/// Detects [`ClockJump`]s by comparing wall-clock and monotonic progress between observations.
#[derive(Debug, Clone, Default)]
pub struct ClockWatch {
    last: Option<(Timestamp, Duration)>,
}

impl ClockWatch {
    /// A watch with no history; the first [`observe`](Self::observe) never reports a jump.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Feeds one reading of both clocks. Call once per frame (or any regular cadence).
    pub fn observe(&mut self, utc: Timestamp, mono: Duration) -> Option<ClockJump> {
        let previous = self.last.replace((utc, mono));
        let (last_utc, last_mono) = previous?;
        // i128 nanoseconds cannot overflow for any pair of valid timestamps.
        let wall_ns = utc.as_nanosecond() - last_utc.as_nanosecond();
        let mono_ns =
            i128::try_from(mono.saturating_sub(last_mono).as_nanos()).unwrap_or(i128::MAX);
        let drift = wall_ns.saturating_sub(mono_ns);
        let magnitude =
            Duration::from_nanos(u64::try_from(drift.unsigned_abs()).unwrap_or(u64::MAX));
        if magnitude <= JUMP_THRESHOLD {
            return None;
        }
        Some(ClockJump {
            kind: if drift > 0 {
                JumpKind::Forward
            } else {
                JumpKind::Backward
            },
            magnitude,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::{ManualTimeSource, TimeSource};
    use jiff::SignedDuration;

    fn clock() -> ManualTimeSource {
        ManualTimeSource::new("2026-03-01T12:00:00Z".parse().unwrap())
    }

    fn observe(w: &mut ClockWatch, c: &ManualTimeSource) -> Option<ClockJump> {
        w.observe(c.now_utc(), c.monotonic())
    }

    #[test]
    fn first_observation_and_steady_time_are_quiet() {
        let c = clock();
        let mut w = ClockWatch::new();
        assert!(observe(&mut w, &c).is_none());
        for _ in 0..100 {
            c.advance(Duration::from_millis(16));
            assert!(observe(&mut w, &c).is_none());
        }
        // A long but consistent gap (e.g. a minute-tick idle repaint) is not a jump.
        c.advance(Duration::from_secs(3600));
        assert!(observe(&mut w, &c).is_none());
    }

    #[test]
    fn forward_set_is_reported_with_its_size() {
        let c = clock();
        let mut w = ClockWatch::new();
        observe(&mut w, &c);
        c.set_utc(
            c.now_utc()
                .checked_add(SignedDuration::from_secs(7200))
                .unwrap(),
        );
        let j = observe(&mut w, &c).unwrap();
        assert_eq!(j.kind, JumpKind::Forward);
        assert_eq!(j.magnitude, Duration::from_secs(7200));
        assert!(observe(&mut w, &c).is_none(), "reported once");
    }

    #[test]
    fn backward_set_is_reported() {
        let c = clock();
        let mut w = ClockWatch::new();
        observe(&mut w, &c);
        c.advance(Duration::from_secs(1));
        observe(&mut w, &c);
        c.set_utc(
            c.now_utc()
                .checked_sub(SignedDuration::from_secs(90))
                .unwrap(),
        );
        let j = observe(&mut w, &c).unwrap();
        assert_eq!(j.kind, JumpKind::Backward);
        assert_eq!(j.magnitude, Duration::from_secs(90));
    }

    #[test]
    fn sleep_looks_like_a_forward_jump_of_the_sleep_length() {
        let c = clock();
        let mut w = ClockWatch::new();
        observe(&mut w, &c);
        // While asleep only the wall clock advances.
        c.set_utc(
            c.now_utc()
                .checked_add(SignedDuration::from_secs(1800))
                .unwrap(),
        );
        let j = observe(&mut w, &c).unwrap();
        assert_eq!(j.kind, JumpKind::Forward);
        assert_eq!(j.magnitude, Duration::from_secs(1800));
    }

    #[test]
    fn jitter_below_threshold_is_ignored() {
        let c = clock();
        let mut w = ClockWatch::new();
        observe(&mut w, &c);
        c.set_utc(
            c.now_utc()
                .checked_add(SignedDuration::from_millis(1500))
                .unwrap(),
        );
        assert!(observe(&mut w, &c).is_none());
    }

    #[test]
    fn extreme_values_do_not_panic() {
        let mut w = ClockWatch::new();
        w.observe(Timestamp::MIN, Duration::ZERO);
        let j = w.observe(Timestamp::MAX, Duration::MAX);
        assert!(j.is_some() || j.is_none()); // only requirement: no overflow panic
        w.observe(Timestamp::MIN, Duration::ZERO);
    }
}
