//! Calendar-period progress (day, year) measured in *real elapsed time*.
//!
//! A local day runs from one local midnight to the next. On DST days that is 23 h or 25 h of real
//! time, so progress is computed from actual instants, never from "24 hours" or the wall-clock
//! reading. If local midnight does not exist (DST gap at 00:00, e.g. Cuba) the period starts at the
//! first valid local time after the gap — jiff's `Date::to_zoned_datetime` implements exactly that rule, and
//! picks the *earlier* instant when midnight occurs twice (fall-back overlap at 00:00).

use std::time::Duration;

use jiff::Timestamp;
use jiff::civil::Date;
use jiff::tz::TimeZone;

/// How far through a calendar period (day/year) we are.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Progress {
    /// Fraction elapsed in `0.0..=1.0`.
    pub fraction: f64,
    /// Real time elapsed since the period began.
    pub elapsed: Duration,
    /// Real time until the period ends.
    pub remaining: Duration,
    /// Total real length of the period (`elapsed + remaining`).
    pub length: Duration,
}

impl Progress {
    /// Progress of `now` within `[start, end)`; `now` is clamped into the interval.
    /// A zero/negative-length interval reports 0 %.
    #[must_use]
    pub fn between(start: Timestamp, end: Timestamp, now: Timestamp) -> Self {
        let length = to_std(end.duration_since(start));
        let elapsed = to_std(now.duration_since(start)).min(length);
        let remaining = length - elapsed;
        let fraction = if length.is_zero() {
            0.0
        } else {
            elapsed.as_secs_f64() / length.as_secs_f64()
        };
        Self {
            fraction,
            elapsed,
            remaining,
            length,
        }
    }
}

/// Negative spans (never expected) become zero rather than panicking or wrapping.
fn to_std(delta: jiff::SignedDuration) -> Duration {
    Duration::try_from(delta).unwrap_or(Duration::ZERO)
}

/// First valid instant of local `date` in `tz` (local midnight, or just after a DST gap).
///
/// Returns `None` only if the instant is not representable (dates at the extreme ends of jiff's range);
/// callers then report an empty period instead of guessing.
pub(crate) fn first_instant_of_local_date(tz: &TimeZone, date: Date) -> Option<Timestamp> {
    date.to_zoned_datetime(tz.clone())
        .ok()
        .map(|z| z.timestamp())
}

/// Progress of `now` through the local calendar day containing it.
pub(crate) fn day_progress(tz: &TimeZone, now: Timestamp) -> Progress {
    let local_date = now.to_zoned_datetime(tz.clone()).date();
    period_progress(tz, now, Some(local_date), local_date.tomorrow().ok())
}

/// Progress of `now` through the local calendar year containing it.
pub(crate) fn year_progress(tz: &TimeZone, now: Timestamp) -> Progress {
    let year = now.to_zoned_datetime(tz.clone()).year();
    let start = Date::new(year, 1, 1).ok();
    let end = year
        .checked_add(1)
        .and_then(|next| Date::new(next, 1, 1).ok());
    period_progress(tz, now, start, end)
}

fn period_progress(
    tz: &TimeZone,
    now: Timestamp,
    start_date: Option<Date>,
    end_date: Option<Date>,
) -> Progress {
    let start = start_date.and_then(|d| first_instant_of_local_date(tz, d));
    let end = end_date.and_then(|d| first_instant_of_local_date(tz, d));
    match (start, end) {
        (Some(s), Some(e)) if e > s => Progress::between(s, e, now),
        // Degenerate zone data or range edge: report an empty period (0 %) rather than guess.
        _ => Progress::between(now, now, now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8) -> Timestamp {
        jiff::civil::date(y, mo, d)
            .at(h, mi, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
    }

    fn zone(name: &str) -> TimeZone {
        TimeZone::get(name).unwrap()
    }

    fn hours(p: &Progress) -> f64 {
        p.length.as_secs_f64() / 3600.0
    }

    #[test]
    fn ordinary_day_is_24_hours_and_halfway_at_noon() {
        // 2026-06-15 12:00 EDT = 16:00Z
        let p = day_progress(&zone("America/New_York"), utc(2026, 6, 15, 16, 0));
        assert!((hours(&p) - 24.0).abs() < 1e-9);
        assert!((p.fraction - 0.5).abs() < 1e-9);
        assert_eq!(p.elapsed + p.remaining, p.length);
    }

    #[test]
    fn spring_forward_day_is_23_hours() {
        let p = day_progress(&zone("America/New_York"), utc(2026, 3, 8, 12, 0));
        assert!((hours(&p) - 23.0).abs() < 1e-9, "got {}", hours(&p));
    }

    #[test]
    fn fall_back_day_is_25_hours() {
        let p = day_progress(&zone("America/New_York"), utc(2026, 11, 1, 12, 0));
        assert!((hours(&p) - 25.0).abs() < 1e-9, "got {}", hours(&p));
    }

    #[test]
    fn progress_is_continuous_across_the_fall_back_overlap() {
        // 01:30 occurs twice on 2026-11-01 in New York:
        // 01:30 EDT = 05:30Z (first occurrence), 01:30 EST = 06:30Z (second occurrence).
        let first = day_progress(&zone("America/New_York"), utc(2026, 11, 1, 5, 30));
        let second = day_progress(&zone("America/New_York"), utc(2026, 11, 1, 6, 30));
        assert!(second.fraction > first.fraction);
        let gap = second.elapsed - first.elapsed;
        assert_eq!(gap, Duration::from_secs(3600));
    }

    #[test]
    fn midnight_gap_starts_day_at_first_valid_time() {
        // Cuba springs forward at 00:00 → 01:00 on 2026-03-08, so that local day has 23 h.
        let havana = zone("America/Havana");
        let p = day_progress(&havana, utc(2026, 3, 8, 12, 0));
        assert!((hours(&p) - 23.0).abs() < 1e-9, "got {}", hours(&p));
        // At 05:00Z the day has just begun (01:00 CDT).
        let start = day_progress(&havana, utc(2026, 3, 8, 5, 0));
        assert_eq!(start.elapsed, Duration::ZERO);
    }

    #[test]
    fn year_progress_handles_leap_years() {
        let p2028 = year_progress(&TimeZone::UTC, utc(2028, 7, 1, 12, 0));
        assert!((hours(&p2028) - 366.0 * 24.0).abs() < 1e-6);
        let p2026 = year_progress(&TimeZone::UTC, utc(2026, 7, 1, 12, 0));
        assert!((hours(&p2026) - 365.0 * 24.0).abs() < 1e-6);
    }

    #[test]
    fn year_progress_at_new_year_is_zero() {
        let p = year_progress(&TimeZone::UTC, utc(2027, 1, 1, 0, 0));
        assert_eq!(p.elapsed, Duration::ZERO);
        assert!(p.fraction.abs() < f64::EPSILON);
    }

    #[test]
    fn skipped_calendar_day_does_not_panic_and_stays_in_range() {
        // Samoa skipped 2011-12-30 entirely (UTC-10 -> UTC+14). The day has no instants of its own.
        let apia = zone("Pacific/Apia");
        for (d, h) in [(29, 12), (30, 12), (31, 0), (31, 12)] {
            let p = day_progress(&apia, utc(2011, 12, d, h, 0));
            assert!((0.0..=1.0).contains(&p.fraction), "{d} {h}: {}", p.fraction);
            assert_eq!(p.elapsed + p.remaining, p.length);
        }
    }

    #[test]
    fn extreme_instants_do_not_panic() {
        for ts in [Timestamp::MIN, Timestamp::MAX, Timestamp::UNIX_EPOCH] {
            let p = year_progress(&zone("America/New_York"), ts);
            assert!((0.0..=1.0).contains(&p.fraction));
            let d = day_progress(&TimeZone::UTC, ts);
            assert!((0.0..=1.0).contains(&d.fraction));
        }
    }

    #[test]
    fn between_clamps_and_handles_empty_interval() {
        let a = utc(2026, 1, 1, 0, 0);
        let b = utc(2026, 1, 2, 0, 0);
        assert!((Progress::between(a, b, utc(2025, 1, 1, 0, 0)).fraction).abs() < f64::EPSILON);
        assert!(
            (Progress::between(a, b, utc(2030, 1, 1, 0, 0)).fraction - 1.0).abs() < f64::EPSILON
        );
        assert!((Progress::between(a, a, a).fraction).abs() < f64::EPSILON);
    }
}
