//! The clock engine: turns a [`TimeSource`] plus a [`ClockZone`] into immutable [`ClockSnapshot`]s.
//!
//! The engine owns no mutable time state. Every snapshot is a pure function of the instant read from
//! the time source, so the same engine works for the real clock and for deterministic tests.

use std::sync::Arc;
use std::time::Duration;

use jiff::Timestamp;
use jiff::ZonedDateTime;
use jiff::tz::TimeZone;

use crate::format::{DateParts, TimeFormat, TimeParts, format_date, format_offset, format_time};
use crate::progress::{Progress, day_progress, year_progress};
use crate::source::TimeSource;

/// Which time zone a clock displays.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClockZone {
    /// The operating system's current local zone. jiff caches the OS zone for up to 5 minutes, so a system
    /// zone change made while the app runs is picked up within that window.
    System,
    /// A named IANA zone, independent of the OS setting. Used for world clocks and for deterministic tests.
    Iana(TimeZone),
}

impl ClockZone {
    /// Looks up an IANA zone (e.g. `"Europe/London"`) in the bundled tz database.
    ///
    /// Returns `None` for unknown names, so untrusted input (a config file, say) can never panic or pick a
    /// zone silently.
    #[must_use]
    pub fn iana(name: &str) -> Option<Self> {
        TimeZone::get(name).ok().map(Self::Iana)
    }

    /// The concrete zone this display zone resolves to right now (crate-internal: keeps jiff types private).
    pub(crate) fn time_zone(&self) -> TimeZone {
        match self {
            Self::System => TimeZone::system(),
            Self::Iana(tz) => tz.clone(),
        }
    }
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
    pub utc: Timestamp,
    /// The instant in the display zone.
    pub local: ZonedDateTime,
    /// Offset of the display zone from UTC, in seconds (east positive).
    pub offset_seconds: i32,
    /// Human readable zone label (IANA name, or the label set via [`ClockEngine::set_system_zone_name`]).
    pub zone_label: String,
    /// `UTC+HH:MM` text for [`offset_seconds`](Self::offset_seconds).
    pub offset_label: String,
    /// Whether daylight-saving time is in effect, as flagged by the tz database (see [`is_dst`]).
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
    /// Local time of day split into display parts. (UI code uses these accessors instead of jiff types so the
    /// date-time library stays an implementation detail of this crate — see ADR-0005.)
    #[must_use]
    pub fn time_parts(&self, fmt: TimeFormat) -> TimeParts {
        format_time(self.local.time(), fmt)
    }

    /// UTC time of day as `HH:MM:SS` parts (24-hour, with seconds).
    #[must_use]
    pub fn utc_time_parts(&self) -> TimeParts {
        format_time(
            self.utc.to_zoned_datetime(TimeZone::UTC).time(),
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
        format_date(self.local.date())
    }

    /// Fraction `0.0..1.0` of the current second that has elapsed (drives sub-second visual effects).
    #[must_use]
    pub fn second_fraction(&self) -> f32 {
        // `rem_euclid` keeps this correct for instants before 1970, where jiff's sub-second part is negative.
        let ms = self.utc.as_nanosecond().rem_euclid(1_000_000_000) / 1_000_000;
        f32::from(u16::try_from(ms).unwrap_or(999)) / 1000.0
    }
}

/// Produces [`ClockSnapshot`]s from an injected [`TimeSource`].
#[derive(Debug, Clone)]
pub struct ClockEngine {
    source: Arc<dyn TimeSource>,
    zone: ClockZone,
}

impl ClockEngine {
    /// Creates an engine reading `source` and displaying `zone`.
    #[must_use]
    pub fn new(source: Arc<dyn TimeSource>, zone: ClockZone) -> Self {
        Self { source, zone }
    }

    /// The configured display zone.
    #[must_use]
    pub fn zone(&self) -> &ClockZone {
        &self.zone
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
    pub fn snapshot_at(&self, utc: Timestamp) -> ClockSnapshot {
        match &self.zone {
            ClockZone::System => {
                // One `TimeZone` value feeds both the offset and the label, so they cannot disagree.
                let tz = TimeZone::system();
                let label = tz
                    .iana_name()
                    .filter(|n| is_plausible_zone_name(n))
                    .unwrap_or("LOCAL")
                    .to_owned();
                build(&tz, utc, label)
            }
            ClockZone::Iana(tz) => build(tz, utc, tz.iana_name().unwrap_or("UTC").to_owned()),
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

fn until_next_boundary(now: Timestamp, tick: Tick) -> Duration {
    let period_ns: i128 = match tick {
        Tick::Second => 1_000_000_000,
        Tick::Minute => 60_000_000_000,
    };
    // Position inside the current period. `rem_euclid` is correct for pre-1970 instants too.
    let into_period = now.as_nanosecond().rem_euclid(period_ns);
    let remaining = u64::try_from(period_ns - into_period).unwrap_or(0);
    Duration::from_nanos(remaining) + TICK_SLACK
}

/// Defence in depth: the label is rendered in the UI, so accept only short IANA-looking identifiers
/// (ASCII letters, digits and `/ _ - +`, at most 64 bytes). Anything else shows as `LOCAL`.
fn is_plausible_zone_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 64
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+'))
}

fn build(tz: &TimeZone, utc: Timestamp, zone_label: String) -> ClockSnapshot {
    let local = utc.to_zoned_datetime(tz.clone());
    let date = local.date();
    ClockSnapshot {
        utc,
        offset_seconds: local.offset().seconds(),
        zone_label,
        offset_label: format_offset(local.offset().seconds()),
        is_dst: is_dst(tz, utc),
        day: day_progress(tz, utc),
        year: year_progress(tz, utc),
        iso_week: u32::try_from(date.iso_week_date().week()).unwrap_or(1),
        day_of_year: u32::try_from(local.day_of_year()).unwrap_or(1),
        days_in_year: u32::try_from(date.days_in_year()).unwrap_or(365),
        local,
    }
}

/// Whether the tz database flags `tz` as being in daylight-saving time at `at`.
///
/// This reads the database's own DST flag, so it is correct for every zone with ordinary DST — including Lord
/// Howe's 30-minute shift and southern-hemisphere zones — with no guessing from January/July offsets.
/// Display-only. See DATA_MODEL.md for the Ireland ("negative DST") note.
fn is_dst(tz: &TimeZone, at: Timestamp) -> bool {
    tz.to_offset_info(at).dst().is_dst()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::source::ManualTimeSource;
    use jiff::SignedDuration;

    fn utc(y: i16, mo: i8, d: i8, h: i8, mi: i8, s: i8) -> Timestamp {
        jiff::civil::date(y, mo, d)
            .at(h, mi, s, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
            .timestamp()
    }

    /// `ts` plus `ms` milliseconds.
    fn plus_ms(ts: Timestamp, ms: i64) -> Timestamp {
        ts.checked_add(SignedDuration::from_millis(ms)).unwrap()
    }

    fn engine(zone: &str, at: Timestamp) -> (ClockEngine, Arc<ManualTimeSource>) {
        let src = Arc::new(ManualTimeSource::new(at));
        let zone = ClockZone::iana(zone).expect("known IANA zone");
        (ClockEngine::new(src.clone(), zone), src)
    }

    const LONDON: &str = "Europe/London";
    const NEW_YORK: &str = "America/New_York";
    const KOLKATA: &str = "Asia/Kolkata";
    const LORD_HOWE: &str = "Australia/Lord_Howe";

    #[test]
    fn snapshot_converts_to_zone() {
        let (e, _) = engine(LONDON, utc(2026, 7, 1, 12, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.offset_seconds, 3600); // BST
        assert_eq!(s.local.hour(), 13);
        assert_eq!(s.zone_label, "Europe/London");
        assert_eq!(s.offset_label, "UTC+01:00");
        assert!(s.is_dst);
    }

    #[test]
    fn winter_is_not_dst() {
        let (e, _) = engine(LONDON, utc(2026, 1, 15, 12, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.offset_seconds, 0);
        assert!(!s.is_dst);
    }

    #[test]
    fn half_hour_zone() {
        let (e, _) = engine(KOLKATA, utc(2026, 1, 1, 0, 0, 0));
        let s = e.snapshot();
        assert_eq!(s.offset_seconds, 19_800);
        assert_eq!((s.local.hour(), s.local.minute()), (5, 30));
        assert_eq!(s.offset_label, "UTC+05:30");
        assert!(!s.is_dst);
    }

    #[test]
    fn lord_howe_has_thirty_minute_dst() {
        let (e, _) = engine(LORD_HOWE, utc(2026, 1, 15, 0, 0, 0));
        let summer = e.snapshot();
        assert_eq!(summer.offset_seconds, 39_600); // +11:00
        assert!(summer.is_dst);
        let winter = e.snapshot_at(utc(2026, 7, 15, 0, 0, 0));
        assert_eq!(winter.offset_seconds, 37_800); // +10:30
        assert!(!winter.is_dst);
    }

    #[test]
    fn day_progress_tracks_the_time_source() {
        let (e, src) = engine(NEW_YORK, utc(2026, 6, 15, 4, 0, 0)); // 00:00 EDT
        assert!(e.snapshot().day.fraction.abs() < 1e-9);
        src.advance(Duration::from_secs(6 * 3600));
        assert!((e.snapshot().day.fraction - 0.25).abs() < 1e-9);
    }

    #[test]
    fn wall_clock_jump_changes_display_but_not_monotonic() {
        let (e, src) = engine(LONDON, utc(2026, 6, 15, 0, 0, 0));
        let mono_before = src.monotonic();
        src.set_utc(utc(2026, 6, 16, 12, 0, 0));
        assert_eq!(e.snapshot().local.day(), 16);
        assert_eq!(src.monotonic(), mono_before);
    }

    #[test]
    fn display_accessors_hide_library_types() {
        let (e, _) = engine(LONDON, plus_ms(utc(2026, 7, 1, 23, 59, 58), 250));
        let s = e.snapshot();
        let t = s.time_parts(TimeFormat::default());
        assert_eq!((t.hours.as_str(), t.minutes.as_str()), ("00", "59")); // BST: 23:59Z = 00:59 next day
        assert_eq!(s.utc_time_parts().hours, "23");
        assert_eq!(s.date_parts().day, 2);
        assert!((s.second_fraction() - 0.25).abs() < 1e-6);
    }

    #[test]
    fn unknown_zone_names_are_rejected_not_guessed() {
        assert!(ClockZone::iana("Mars/Olympus_Mons").is_none());
        assert!(ClockZone::iana("").is_none());
        assert!(ClockZone::iana("../../etc/passwd").is_none());
        assert!(ClockZone::iana("Europe/London").is_some());
    }

    #[test]
    fn pre_1970_instants_tick_and_fraction_correctly() {
        // 1969-12-31T23:59:59.750Z: jiff stores a negative sub-second part here.
        let at = plus_ms(utc(1969, 12, 31, 23, 59, 59), 750);
        let (e, _) = engine(LONDON, at);
        assert_eq!(
            e.time_until_next_tick(Tick::Second),
            Duration::from_millis(250) + TICK_SLACK
        );
        assert!((e.snapshot().second_fraction() - 0.75).abs() < 1e-6);
    }

    #[test]
    fn extreme_instants_do_not_panic() {
        for ts in [Timestamp::MIN, Timestamp::MAX] {
            let (e, _) = engine(NEW_YORK, ts);
            let s = e.snapshot();
            assert!((0.0..=1.0).contains(&s.day.fraction));
            let _ = e.time_until_next_tick(Tick::Minute);
        }
    }

    #[test]
    fn ireland_is_not_reported_inverted() {
        // The previous January/July heuristic reported Ireland's DST inverted ("negative DST" in the tz
        // database). Reading the database's own flag fixes that; pinned here so a tzdb change is noticed.
        let (e, _) = engine("Europe/Dublin", utc(2026, 7, 1, 12, 0, 0));
        let summer = e.snapshot();
        let winter = e.snapshot_at(utc(2026, 1, 15, 12, 0, 0));
        assert_eq!((summer.offset_seconds, summer.is_dst), (3600, true));
        assert_eq!((winter.offset_seconds, winter.is_dst), (0, false));
    }

    #[test]
    fn calendar_fields() {
        let (e, _) = engine(LONDON, utc(2028, 12, 31, 12, 0, 0));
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
        let at = plus_ms(utc(2026, 1, 1, 0, 0, 7), 250);
        let (e, _) = engine(LONDON, at);
        assert_eq!(
            e.time_until_next_tick(Tick::Second),
            Duration::from_millis(750) + TICK_SLACK
        );
    }

    #[test]
    fn next_tick_minute() {
        let (e, _) = engine(LONDON, utc(2026, 1, 1, 0, 0, 45));
        assert_eq!(
            e.time_until_next_tick(Tick::Minute),
            Duration::from_secs(15) + TICK_SLACK
        );
    }

    #[test]
    fn next_tick_is_never_zero_on_the_boundary() {
        let (e, _) = engine(LONDON, utc(2026, 1, 1, 0, 0, 0));
        assert!(e.time_until_next_tick(Tick::Second) >= Duration::from_secs(1));
    }

    #[test]
    fn system_zone_snapshot_is_self_consistent() {
        // Depends on the machine's zone, so only invariants are asserted.
        let src = Arc::new(ManualTimeSource::new(utc(2026, 6, 15, 12, 0, 0)));
        let e = ClockEngine::new(src, ClockZone::System);
        let s = e.snapshot();
        assert!(!s.zone_label.is_empty());
        assert!(s.zone_label == "LOCAL" || is_plausible_zone_name(&s.zone_label));
        assert_eq!(s.local.timestamp(), s.utc);
        assert!((0.0..=1.0).contains(&s.day.fraction));
    }

    #[test]
    fn zone_name_validation() {
        for ok in [
            "Europe/London",
            "America/Argentina/Buenos_Aires",
            "Etc/GMT+5",
            "UTC",
        ] {
            assert!(is_plausible_zone_name(ok), "{ok}");
        }
        for bad in [
            "",
            "a b",
            "x\ny",
            "../../etc",
            &"z".repeat(65),
            "Zone;rm",
            "Ünï",
        ] {
            assert!(!is_plausible_zone_name(bad), "{bad:?}");
        }
    }
}
