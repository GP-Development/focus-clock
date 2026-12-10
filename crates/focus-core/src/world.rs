//! World clock: the same instant shown in several IANA zones, with the difference from the local zone.
//!
//! Zones come from the config as validated name strings; [`WorldClock::new`] resolves them against the bundled tz
//! database and reports which names were unknown instead of failing. Day/night is derived from the zone's local
//! hour until astronomy (roadmap M7) provides sun altitude.

use jiff::Timestamp;
use jiff::tz::TimeZone;

use crate::engine::ClockZone;
use crate::format::{DateParts, TimeFormat, TimeParts, format_date, format_offset, format_time};

/// Most entries a world clock shows.
pub const MAX_WORLD_ENTRIES: usize = 12;
/// Local hours counted as daytime: `06:00 <= hour < 18:00`.
pub const DAY_START_HOUR: i8 = 6;
/// First local hour that counts as night again.
pub const DAY_END_HOUR: i8 = 18;

/// A requested world-clock entry (display label plus IANA zone name).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldSpec {
    /// Label shown in the UI (already sanitised by the config layer; sanitised again defensively by length).
    pub label: String,
    /// IANA zone name, e.g. `Asia/Tokyo`.
    pub zone: String,
}

#[derive(Debug, Clone)]
struct Entry {
    label: String,
    zone_name: String,
    tz: TimeZone,
}

/// One displayed row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WorldRow {
    /// Label.
    pub label: String,
    /// IANA name.
    pub zone_name: String,
    /// Local time parts in that zone.
    pub time: TimeParts,
    /// Local date parts in that zone.
    pub date: DateParts,
    /// `UTC+HH:MM`.
    pub offset_label: String,
    /// Offset from UTC in seconds.
    pub offset_seconds: i32,
    /// This zone's offset minus the home zone's offset, in seconds (positive = ahead of home).
    pub delta_seconds: i32,
    /// Human text for the difference, e.g. `+5H 30M`, `-8H`, `SAME`.
    pub delta_label: String,
    /// Calendar-day difference from the home zone (`-1` yesterday, `0` same day, `1` tomorrow, …).
    pub day_shift: i8,
    /// Whether the zone's local hour is daytime.
    pub is_day: bool,
    /// tz-database DST flag.
    pub is_dst: bool,
}

/// A configured set of zones.
#[derive(Debug, Clone, Default)]
pub struct WorldClock {
    entries: Vec<Entry>,
}

impl WorldClock {
    /// Resolves `specs` (at most [`MAX_WORLD_ENTRIES`] are used). Unknown zone names are skipped and returned so
    /// the caller can tell the user.
    #[must_use]
    pub fn new(specs: &[WorldSpec]) -> (Self, Vec<String>) {
        let mut entries = Vec::new();
        let mut unknown = Vec::new();
        for spec in specs.iter().take(MAX_WORLD_ENTRIES * 2) {
            if entries.len() >= MAX_WORLD_ENTRIES {
                break;
            }
            match ClockZone::iana(&spec.zone) {
                Some(ClockZone::Iana(tz)) => entries.push(Entry {
                    label: spec.label.chars().take(24).collect(),
                    zone_name: tz
                        .iana_name()
                        .map_or_else(|| spec.zone.clone(), str::to_owned),
                    tz,
                }),
                _ => unknown.push(spec.zone.chars().take(64).collect()),
            }
        }
        (Self { entries }, unknown)
    }

    /// Number of resolved entries.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` if nothing resolved.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Rows for instant `utc`, with differences measured against `home` (the zone the main clock displays).
    #[must_use]
    pub fn rows(&self, utc: Timestamp, home: &ClockZone, fmt: TimeFormat) -> Vec<WorldRow> {
        let home_tz = match home {
            ClockZone::System => TimeZone::system(),
            ClockZone::Iana(tz) => tz.clone(),
        };
        let home_local = utc.to_zoned_datetime(home_tz);
        let home_offset = home_local.offset().seconds();
        let home_date = home_local.date();

        self.entries
            .iter()
            .map(|e| {
                let local = utc.to_zoned_datetime(e.tz.clone());
                let offset = local.offset().seconds();
                let delta = offset.saturating_sub(home_offset);
                let day_shift = home_date
                    .until(local.date())
                    .map_or(0, |span| span.get_days())
                    .clamp(-3, 3);
                let hour = local.hour();
                WorldRow {
                    label: e.label.clone(),
                    zone_name: e.zone_name.clone(),
                    time: format_time(local.time(), fmt),
                    date: format_date(local.date()),
                    offset_label: format_offset(offset),
                    offset_seconds: offset,
                    delta_seconds: delta,
                    delta_label: format_delta(delta),
                    day_shift: i8::try_from(day_shift).unwrap_or(0),
                    is_day: (DAY_START_HOUR..DAY_END_HOUR).contains(&hour),
                    is_dst: e.tz.to_offset_info(utc).dst().is_dst(),
                }
            })
            .collect()
    }
}

/// `+5H 30M`, `-8H`, `+45M`, or `SAME` for a signed difference in seconds.
#[must_use]
pub fn format_delta(seconds: i32) -> String {
    if seconds == 0 {
        return "SAME".to_owned();
    }
    let sign = if seconds < 0 { '-' } else { '+' };
    let total_minutes = seconds.unsigned_abs() / 60;
    let (h, m) = (total_minutes / 60, total_minutes % 60);
    match (h, m) {
        (0, m) => format!("{sign}{m}M"),
        (h, 0) => format!("{sign}{h}H"),
        (h, m) => format!("{sign}{h}H {m}M"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(label: &str, zone: &str) -> WorldSpec {
        WorldSpec {
            label: label.into(),
            zone: zone.into(),
        }
    }

    fn utc(s: &str) -> Timestamp {
        s.parse().unwrap()
    }

    fn home(zone: &str) -> ClockZone {
        ClockZone::iana(zone).unwrap()
    }

    const FMT: TimeFormat = TimeFormat {
        hour12: false,
        seconds: true,
        millis: false,
    };

    #[test]
    fn rows_show_local_time_offset_and_difference() {
        let (w, unknown) = WorldClock::new(&[
            spec("TOKYO", "Asia/Tokyo"),
            spec("DELHI", "Asia/Kolkata"),
            spec("NYC", "America/New_York"),
        ]);
        assert!(unknown.is_empty());
        let rows = w.rows(utc("2026-01-15T12:00:00Z"), &home("Europe/London"), FMT);
        assert_eq!(rows[0].time.hours, "21");
        assert_eq!(rows[0].delta_label, "+9H");
        assert_eq!(rows[1].time.hours, "17");
        assert_eq!(rows[1].time.minutes, "30");
        assert_eq!(rows[1].delta_label, "+5H 30M");
        assert_eq!(rows[1].offset_label, "UTC+05:30");
        assert_eq!(rows[2].delta_label, "-5H");
        assert_eq!(rows[2].day_shift, 0);
    }

    #[test]
    fn day_shift_and_day_night() {
        let (w, _) = WorldClock::new(&[
            spec("AUCKLAND", "Pacific/Auckland"),
            spec("HONOLULU", "Pacific/Honolulu"),
        ]);
        // 20:00 in London on 15 Jan: it is already the 16th, 09:00 (summer) in Auckland, and 10:00 on the 15th in Honolulu.
        let rows = w.rows(utc("2026-01-15T20:00:00Z"), &home("Europe/London"), FMT);
        assert_eq!(rows[0].day_shift, 1);
        assert!(rows[0].is_day);
        assert!(rows[0].is_dst);
        assert_eq!(rows[1].day_shift, 0);
        let night = w.rows(utc("2026-01-15T03:00:00Z"), &home("Europe/London"), FMT);
        assert_eq!(night[1].day_shift, -1); // 17:00 on the 14th in Honolulu
        assert!(night[1].is_day);
        assert!(!w.rows(utc("2026-01-15T10:00:00Z"), &home("Europe/London"), FMT)[1].is_day); // 00:00 in Honolulu
    }

    #[test]
    fn day_night_boundaries() {
        let (w, _) = WorldClock::new(&[spec("UTC", "UTC")]);
        let h = home("UTC");
        let is_day = |t| w.rows(utc(t), &h, FMT)[0].is_day;
        assert!(!is_day("2026-06-01T05:59:59Z"));
        assert!(is_day("2026-06-01T06:00:00Z"));
        assert!(is_day("2026-06-01T17:59:59Z"));
        assert!(!is_day("2026-06-01T18:00:00Z"));
    }

    #[test]
    fn difference_follows_dst_changes() {
        let (w, _) = WorldClock::new(&[spec("NYC", "America/New_York")]);
        let h = home("Europe/London");
        // US and UK change clocks on different dates, so the gap is 4 h for a few weeks in March.
        assert_eq!(
            w.rows(utc("2026-03-15T12:00:00Z"), &h, FMT)[0].delta_label,
            "-4H"
        );
        assert_eq!(
            w.rows(utc("2026-02-15T12:00:00Z"), &h, FMT)[0].delta_label,
            "-5H"
        );
        assert_eq!(
            w.rows(utc("2026-07-15T12:00:00Z"), &h, FMT)[0].delta_label,
            "-5H"
        );
    }

    #[test]
    fn unknown_zones_are_reported_not_fatal_and_hostile_names_are_inert() {
        let long = "x".repeat(10_000);
        let (w, unknown) = WorldClock::new(&[
            spec("OK", "Europe/Paris"),
            spec("BAD", "Mars/Olympus_Mons"),
            spec("EVIL", "../../etc/passwd"),
            spec("EMPTY", ""),
            spec("LONG", &long),
            spec("NUL", "Europe/Paris\0"),
        ]);
        assert_eq!(w.len(), 1);
        assert_eq!(unknown.len(), 5);
        assert!(unknown.iter().all(|u| u.chars().count() <= 64));
    }

    #[test]
    fn entry_count_is_capped() {
        let specs: Vec<_> = (0..100).map(|i| spec(&format!("Z{i}"), "UTC")).collect();
        let (w, _) = WorldClock::new(&specs);
        assert_eq!(w.len(), MAX_WORLD_ENTRIES);
    }

    #[test]
    fn delta_labels() {
        assert_eq!(format_delta(0), "SAME");
        assert_eq!(format_delta(45 * 60), "+45M");
        assert_eq!(format_delta(-12 * 3600), "-12H");
        assert_eq!(format_delta(-(9 * 3600 + 30 * 60)), "-9H 30M");
        assert_eq!(format_delta(i32::MIN), "-596523H 14M"); // total: never panics on extreme input
    }
}
