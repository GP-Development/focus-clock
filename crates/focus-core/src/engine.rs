//! The clock engine: turns a [`TimeSource`] plus a [`ClockZone`] into immutable [`ClockSnapshot`]s.
//!
//! The engine owns no mutable time state. Every snapshot is a pure function of the instant read from
//! the time source, so the same engine works for the real clock and for deterministic tests.

use std::sync::Arc;
use std::time::Duration;

use chrono::{DateTime, Datelike, FixedOffset, Local, NaiveDate, Offset, TimeZone, Timelike, Utc};
use chrono_tz::Tz;

use crate::format::{DateParts, TimeFormat, TimeParts, format_date, format_offset, format_time};
use crate::progress::{Progress, day_progress, year_progress};
use crate::source::TimeSource;

/// Which time zone a clock displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClockZone {
    /// The operating system's current local zone (follows system changes while running).
    System,
    /// A named IANA zone, independent of the OS setting. Used for world clocks and for deterministic tests.
    Iana(Tz),
}

/// Granularity at which the displayed digits change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tick {
    /// Digits change every second.
    Second,
    /// Digits change every minute.
    Minute,
}

/// Slack added to tick deadlines so that waking "on" the boundary does not land a hair *before* it
/// and display the old second again.
const TICK_SLACK: Duration = Duration::from_millis(2);

/// Everything the UI needs to know about "now", computed once per frame.
#[derive(Debug, Clone, PartialEq)]
pub struct ClockSnapshot {
    /// The instant in UTC.
    pub utc: DateTime<Utc>,
    /// The instant in the display zone.
    pub local: DateTime<FixedOffset>,
    /// Offset of the display zone from UTC, in seconds (east positive).
    pub offset_seconds: i32,
    /// Human readable zone label (IANA name, or the label set via [`ClockEngine::set_system_zone_name`]).
    pub zone_label: String,
    /// `UTC+HH:MM` text for [`offset_seconds`](Self::offset_seconds).
    pub offset_label: String,
    /// Whether daylight-saving time appears to be in effect (see [`is_dst`]).
    pub is_dst: bool,
    /// Progress through the local calendar day (DST-aware real length).
    pub day: Progress,
    /// Progress through the local calendar year.
    pub year: Progress,
    /// ISO-8601 week number (1–53).
    pub iso_week: u32,
    /// Day of the local year (1–366).
    pub day_of_year: u32,
    /// Number of days in the local year (365 or 366).
    pub days_in_year: u32,
}

impl ClockSnapshot {
    /// Local time of day split into display parts. (UI code uses these accessors instead of chrono types so the
    /// date-time library stays an implementation detail of this crate — see ADR-0005.)
    #[must_use]
    pub fn time_parts(&self, fmt: TimeFormat) -> TimeParts {
        format_time(&self.local, fmt)
    }

    /// UTC time of day as `HH:MM:SS` parts (24-hour, with seconds).
    #[must_use]
    pub fn utc_time_parts(&self) -> TimeParts {
        format_time(
            &self.utc.fixed_offset(),
            TimeFormat {
                hour12: false,
                seconds: true,
                millis: false,
            },
        )
    }

    /// Local calendar date split into display parts.
    #[must_use]
    pub fn date_parts(&self) -> DateParts {
        format_date(&self.local)
    }

    /// Fraction `0.0..1.0` of the current second that has elapsed (drives sub-second visual effects).
    #[must_use]
    pub fn second_fraction(&self) -> f32 {
        f32::from(u16::try_from(self.utc.nanosecond().min(999_999_999) / 1_000_000).unwrap_or(999))
            / 1000.0
    }
}

/// Produces [`ClockSnapshot`]s from an injected [`TimeSource`].
#[derive(Debug, Clone)]
pub struct ClockEngine {
    source: Arc<dyn TimeSource>,
    zone: ClockZone,
    system_zone_name: Option<String>,
}

impl ClockEngine {
    /// Creates an engine reading `source` and displaying `zone`.
    #[must_use]
    pub fn new(source: Arc<dyn TimeSource>, zone: ClockZone) -> Self {
        Self {
            source,
            zone,
            system_zone_name: None,
        }
    }

    /// Sets the label shown for [`ClockZone::System`] (e.g. the IANA name discovered by the platform layer).
    pub fn set_system_zone_name(&mut self, name: Option<String>) {
        self.system_zone_name = name;
    }

    /// The configured display zone.
    #[must_use]
    pub fn zone(&self) -> ClockZone {
        self.zone
    }

    /// The underlying time source.
    #[must_use]
    pub fn source(&self) -> &Arc<dyn TimeSource> {
        &self.source
    }

    /// Snapshot of the current instant.
    #[must_use]
    pub fn snapshot(&self) -> ClockSnapshot {
        self.snapshot_at(self.source.now_utc())
    }

    /// Snapshot of an arbitrary instant (used by tests and by future "what time is it there" features).
    #[must_use]
    pub fn snapshot_at(&self, utc: DateTime<Utc>) -> ClockSnapshot {
        match self.zone {
            ClockZone::System => build(
                &Local,
                utc,
                self.system_zone_name
                    .clone()
                    .unwrap_or_else(|| "LOCAL".to_owned()),
            ),
            ClockZone::Iana(tz) => build(&tz, utc, tz.name().to_owned()),
        }
    }

    /// Time until the displayed digits next change (always `> 0`).
    ///
    /// Uses UTC-aligned boundaries; every real-world zone offset is a whole number of minutes today,
    /// so second and minute boundaries coincide with local ones.
    #[must_use]
    pub fn time_until_next_tick(&self, tick: Tick) -> Duration {
        until_next_boundary(self.source.now_utc(), tick)
    }
}

fn until_next_boundary(now: DateTime<Utc>, tick: Tick) -> Duration {
    let period_ns: i64 = match tick {
        Tick::Second => 1_000_000_000,
        Tick::Minute => 60_000_000_000,
    };
    let sub_second_ns = i64::from(now.nanosecond().min(999_999_999));
    let into_period = match tick {
        Tick::Second => sub_second_ns,
        Tick::Minute => i64::from(now.second().min(59)) * 1_000_000_000 + sub_second_ns,
    };
    let remaining = u64::try_from(period_ns - into_period).unwrap_or(0);
    Duration::from_nanos(remaining) + TICK_SLACK
}

fn build<Z: TimeZone>(tz: &Z, utc: DateTime<Utc>, zone_label: String) -> ClockSnapshot {
    let local = utc.with_timezone(tz).fixed_offset();
    let offset_seconds = local.offset().local_minus_utc();
    let year = local.year();
    ClockSnapshot {
        utc,
        local,
        offset_seconds,
        zone_label,
        offset_label: format_offset(offset_seconds),
        is_dst: is_dst(tz, year, offset_seconds),
        day: day_progress(tz, utc),
        year: year_progress(tz, utc),
        iso_week: local.iso_week().week(),
        day_of_year: local.ordinal(),
        days_in_year: days_in_year(year),
    }
}

/// Heuristic DST detection: the zone is "in DST" when its current offset exceeds the *smaller* of
/// its 1 January and 1 July offsets that year. Correct for all current zones with ordinary DST
/// (including Lord Howe's 30-minute shift and southern-hemisphere zones). Zones with "negative DST"
/// (Ireland) are reported inverted; this is display-only and documented in DATA_MODEL.md.
fn is_dst<Z: TimeZone>(tz: &Z, year: i32, current_offset: i32) -> bool {
    let offset_at = |month: u32| -> Option<i32> {
        let date = NaiveDate::from_ymd_opt(year, month, 1)?.and_hms_opt(12, 0, 0)?;
        Some(tz.offset_from_utc_datetime(&date).fix().local_minus_utc())
    };
    match (offset_at(1), offset_at(7)) {
        (Some(jan), Some(jul)) => jan != jul && current_offset > jan.min(jul),
        _ => false,
    }
}

fn days_in_year(year: i32) -> u32 {
    match (
        NaiveDate::from_ymd_opt(year, 1, 1),
        NaiveDate::from_ymd_opt(year + 1, 1, 1),
    ) {
        (Some(a), Some(b)) => u32::try_from((b - a).num_days()).unwrap_or(365),
        _ => 365,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ManualTimeSource;
    use chrono::TimeDelta;
    use chrono_tz::{America::New_York, Asia::Kolkata, Australia::Lord_Howe, Europe::London};

    fn utc(y: i32, mo: u32, d: u32, h: u32, mi: u32, s: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(y, mo, d, h, mi, s).unwrap()
    }

    fn engine(zone: Tz, at: DateTime<Utc>) -> (ClockEngine, Arc<ManualTimeSource>) {
        let src = Arc::new(ManualTimeSource::new(at));
        (ClockEngine::new(src.clone(), ClockZone::Iana(zone)), src)
    }

    #[test]
    fn snapshot_converts_to_zone() {
        let (e, _) = engine(London, utc(2026, 7, 1, 12, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.offset_seconds, 3600); // BST
        assert_eq!(s.local.hour(), 13);
        assert_eq!(s.zone_label, "Europe/London");
        assert_eq!(s.offset_label, "UTC+01:00");
        assert!(s.is_dst);
    }

    #[test]
    fn winter_is_not_dst() {
        let (e, _) = engine(London, utc(2026, 1, 15, 12, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.offset_seconds, 0);
        assert!(!s.is_dst);
    }

    #[test]
    fn half_hour_zone() {
        let (e, _) = engine(Kolkata, utc(2026, 1, 1, 0, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.offset_seconds, 19_800);
        assert_eq!((s.local.hour(), s.local.minute()), (5, 30));
        assert_eq!(s.offset_label, "UTC+05:30");
        assert!(!s.is_dst);
    }

    #[test]
    fn lord_howe_has_thirty_minute_dst() {
        let (e, _) = engine(Lord_Howe, utc(2026, 1, 15, 0, 0, 0));
        let summer = e.snapshot();
        assert_eq!(summer.offset_seconds, 39_600); // +11:00
        assert!(summer.is_dst);
        let winter = e.snapshot_at(utc(2026, 7, 15, 0, 0, 0));
        assert_eq!(winter.offset_seconds, 37_800); // +10:30
        assert!(!winter.is_dst);
    }

    #[test]
    fn day_progress_tracks_the_time_source() {
        let (e, src) = engine(New_York, utc(2026, 6, 15, 4, 0, 0)); // 00:00 EDT
        assert!(e.snapshot().day.fraction.abs() < 1e-9);
        src.advance(Duration::from_secs(6 * 3600));
        assert!((e.snapshot().day.fraction - 0.25).abs() < 1e-9);
    }

    #[test]
    fn wall_clock_jump_changes_display_but_not_monotonic() {
        let (e, src) = engine(London, utc(2026, 6, 15, 0, 0, 0));
        let mono_before = src.monotonic();
        src.set_utc(utc(2026, 6, 16, 12, 0, 0));
        assert_eq!(e.snapshot().local.day(), 16);
        assert_eq!(src.monotonic(), mono_before);
    }

    #[test]
    fn display_accessors_hide_chrono_types() {
        let (e, _) = engine(
            London,
            utc(2026, 7, 1, 23, 59, 58) + TimeDelta::milliseconds(250),
        );
        let s = e.snapshot();
        let t = s.time_parts(TimeFormat::default());
        assert_eq!((t.hours.as_str(), t.minutes.as_str()), ("00", "59")); // BST: 23:59Z = 00:59 next day
        assert_eq!(s.utc_time_parts().hours, "23");
        assert_eq!(s.date_parts().day, 2);
        assert!((s.second_fraction() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn calendar_fields() {
        let (e, _) = engine(London, utc(2028, 12, 31, 12, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.day_of_year, 366);
        assert_eq!(s.days_in_year, 366);
        assert_eq!(s.iso_week, 52);
        let s2 = e.snapshot_at(utc(2026, 12, 10, 12, 0, 0));
        assert_eq!(
            (s2.day_of_year, s2.days_in_year, s2.iso_week),
            (344, 365, 50)
        );
    }

    #[test]
    fn next_tick_second() {
        let at = utc(2026, 1, 1, 0, 0, 7) + TimeDelta::milliseconds(250);
        let (e, _) = engine(London, at);
        assert_eq!(
            e.time_until_next_tick(Tick::Second),
            Duration::from_millis(750) + TICK_SLACK
        );
    }

    #[test]
    fn next_tick_minute() {
        let (e, _) = engine(London, utc(2026, 1, 1, 0, 0, 45));
        assert_eq!(
            e.time_until_next_tick(Tick::Minute),
            Duration::from_secs(15) + TICK_SLACK
        );
    }

    #[test]
    fn next_tick_is_never_zero_on_the_boundary() {
        let (e, _) = engine(London, utc(2026, 1, 1, 0, 0, 0));
        assert!(e.time_until_next_tick(Tick::Second) >= Duration::from_secs(1));
    }

    #[test]
    fn system_zone_snapshot_is_self_consistent() {
        // Depends on the machine's zone, so only invariants are asserted.
        let src = Arc::new(ManualTimeSource::new(utc(2026, 6, 15, 12, 0, 0)));
        let mut e = ClockEngine::new(src, ClockZone::System);
        assert_eq!(e.snapshot().zone_label, "LOCAL");
        e.set_system_zone_name(Some("Test/Zone".into()));
        let s = e.snapshot();
        assert_eq!(s.zone_label, "Test/Zone");
        assert_eq!(s.local.with_timezone(&Utc), s.utc);
        assert!((0.0..=1.0).contains(&s.day.fraction));
    }
}
