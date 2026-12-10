//! Calendar-period progress (day, year) measured in *real elapsed time*.
//!
//! A local day runs from one local midnight to the next. On DST days that is 23 h or 25 h of real
//! time, so progress is computed from actual instants, never from "24 hours" or the wall-clock
//! reading. If local midnight does not exist (DST gap at 00:00, e.g. Cuba) the period starts at the
//! first valid local time after the gap.

use std::time::Duration;

use chrono::{DateTime, Datelike, LocalResult, NaiveDate, TimeDelta, TimeZone, Utc};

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
    pub fn between(start: DateTime<Utc>, end: DateTime<Utc>, now: DateTime<Utc>) -> Self {
        let length = to_std(end - start);
        let elapsed = to_std(now - start).min(length);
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

fn to_std(delta: TimeDelta) -> Duration {
    delta.to_std().unwrap_or(Duration::ZERO)
}

/// First valid instant of local `date` in `tz` (local midnight, or just after a DST gap).
///
/// Returns `None` only if no valid local time exists for the whole date (e.g. Samoa skipping
/// 2011-12-30); callers then fall back to the next date.
pub(crate) fn first_instant_of_local_date<Z: TimeZone>(
    tz: &Z,
    date: NaiveDate,
) -> Option<DateTime<Utc>> {
    let midnight = date.and_hms_opt(0, 0, 0)?;
    // 15-minute steps cover every real-world gap size (the largest practical gaps are 1–2 h).
    for step in 0..(24 * 4) {
        let candidate = midnight + TimeDelta::minutes(15 * step);
        match tz.from_local_datetime(&candidate) {
            LocalResult::Single(dt) => return Some(dt.with_timezone(&Utc)),
            // Fall-back overlap: the earlier of the two instants is the true start.
            LocalResult::Ambiguous(earliest, _) => return Some(earliest.with_timezone(&Utc)),
            LocalResult::None => {}
        }
    }
    None
}

/// Progress of `now` through the local calendar day containing it.
pub(crate) fn day_progress<Z: TimeZone>(tz: &Z, now: DateTime<Utc>) -> Progress {
    let local_date = now.with_timezone(tz).date_naive();
    period_progress(tz, now, local_date, local_date.succ_opt())
}

/// Progress of `now` through the local calendar year containing it.
pub(crate) fn year_progress<Z: TimeZone>(tz: &Z, now: DateTime<Utc>) -> Progress {
    let year = now.with_timezone(tz).year();
    let start = NaiveDate::from_ymd_opt(year, 1, 1);
    let end = NaiveDate::from_ymd_opt(year + 1, 1, 1);
    match start {
        Some(s) => period_progress(tz, now, s, end),
        None => Progress::between(now, now, now),
    }
}

fn period_progress<Z: TimeZone>(
    tz: &Z,
    now: DateTime<Utc>,
    start_date: NaiveDate,
    end_date: Option<NaiveDate>,
) -> Progress {
    let start = first_instant_of_local_date(tz, start_date);
    let end = end_date.and_then(|d| first_instant_of_local_date(tz, d));
    match (start, end) {
        (Some(s), Some(e)) if e > s => Progress::between(s, e, now),
        // Degenerate zone data: report an empty period (0 %) rather than guess.
        _ => Progress::between(now, now, now),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono_tz::{America::New_York, Tz};

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, 0).unwrap()
    }

    fn hours(p: &Progress) -> f64 {
        p.length.as_secs_f64() / 3600.0
    }

    #[test]
    fn ordinary_day_is_24_hours_and_halfway_at_noon() {
        // 2026-06-15 12:00 EDT = 16:00Z
        let p = day_progress(&New_York, utc(2026, 6, 15, 16, 0));
        assert!((hours(&p) - 24.0).abs() < 1e-9);
        assert!((p.fraction - 0.5).abs() < 1e-9);
        assert_eq!(p.elapsed + p.remaining, p.length);
    }

    #[test]
    fn spring_forward_day_is_23_hours() {
        let p = day_progress(&New_York, utc(2026, 3, 8, 12, 0));
        assert!((hours(&p) - 23.0).abs() < 1e-9, "got {}", hours(&p));
    }

    #[test]
    fn fall_back_day_is_25_hours() {
        let p = day_progress(&New_York, utc(2026, 11, 1, 12, 0));
        assert!((hours(&p) - 25.0).abs() < 1e-9, "got {}", hours(&p));
    }

    #[test]
    fn progress_is_continuous_across_the_fall_back_overlap() {
        // 01:30 occurs twice on 2026-11-01 in New York:
        // 01:30 EDT = 05:30Z (first occurrence), 01:30 EST = 06:30Z (second occurrence).
        let first = day_progress(&New_York, utc(2026, 11, 1, 5, 30));
        let second = day_progress(&New_York, utc(2026, 11, 1, 6, 30));
        assert!(second.fraction > first.fraction);
        let gap = second.elapsed - first.elapsed;
        assert_eq!(gap, Duration::from_secs(3600));
    }

    #[test]
    fn midnight_gap_starts_day_at_first_valid_time() {
        // Cuba springs forward at 00:00 → 01:00 on 2026-03-08, so that local day has 23 h.
        let havana: Tz = "America/Havana".parse().unwrap();
        let p = day_progress(&havana, utc(2026, 3, 8, 12, 0));
        assert!((hours(&p) - 23.0).abs() < 1e-9, "got {}", hours(&p));
        // At 05:00Z the day has just begun (01:00 CDT).
        let start = day_progress(&havana, utc(2026, 3, 8, 5, 0));
        assert_eq!(start.elapsed, Duration::ZERO);
    }

    #[test]
    fn year_progress_handles_leap_years() {
        let p2028 = year_progress(&chrono::Utc, utc(2028, 7, 1, 12, 0));
        assert!((hours(&p2028) - 366.0 * 24.0).abs() < 1e-6);
        let p2026 = year_progress(&chrono::Utc, utc(2026, 7, 1, 12, 0));
        assert!((hours(&p2026) - 365.0 * 24.0).abs() < 1e-6);
    }

    #[test]
    fn year_progress_at_new_year_is_zero() {
        let p = year_progress(&chrono::Utc, utc(2027, 1, 1, 0, 0));
        assert_eq!(p.elapsed, Duration::ZERO);
        assert!(p.fraction.abs() < f64::EPSILON);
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
