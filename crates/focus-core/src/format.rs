//! Pure formatting of a local date-time into displayable parts.
//!
//! Month and weekday names are fixed English tables (not OS-locale dependent) so output is
//! deterministic in tests; localisation is a future concern.

use chrono::{DateTime, Datelike, FixedOffset, Timelike};

/// How the time of day should be presented.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TimeFormat {
    /// 12-hour clock with AM/PM when `true`, 24-hour otherwise.
    pub hour12: bool,
    /// Include seconds.
    pub seconds: bool,
    /// Include milliseconds (implies the caller repaints continuously).
    pub millis: bool,
}

impl Default for TimeFormat {
    fn default() -> Self {
        Self {
            hour12: false,
            seconds: true,
            millis: false,
        }
    }
}

/// The displayable pieces of a time of day, each already zero-padded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimeParts {
    /// Hours, two digits (`"00"`–`"23"`, or `"01"`–`"12"` on a 12-hour clock).
    pub hours: String,
    /// Minutes, two digits.
    pub minutes: String,
    /// Seconds, two digits, if requested.
    pub seconds: Option<String>,
    /// Milliseconds, three digits, if requested.
    pub millis: Option<String>,
    /// `"AM"` / `"PM"` on a 12-hour clock.
    pub meridiem: Option<&'static str>,
}

/// Splits `local` into display parts according to `fmt`.
#[must_use]
pub fn format_time(local: &DateTime<FixedOffset>, fmt: TimeFormat) -> TimeParts {
    let h24 = local.hour();
    let (hours, meridiem) = if fmt.hour12 {
        let h = match h24 % 12 {
            0 => 12,
            other => other,
        };
        (h, Some(if h24 < 12 { "AM" } else { "PM" }))
    } else {
        (h24, None)
    };
    TimeParts {
        hours: format!("{hours:02}"),
        minutes: format!("{:02}", local.minute()),
        // `second()` is 0..=59 and `nanosecond()` can reach 1.999e9 during a leap second: clamp for display.
        seconds: fmt
            .seconds
            .then(|| format!("{:02}", local.second().min(59))),
        millis: fmt
            .millis
            .then(|| format!("{:03}", (local.nanosecond() / 1_000_000).min(999))),
        meridiem,
    }
}

/// The displayable pieces of a calendar date.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DateParts {
    /// Upper-case weekday, e.g. `"WEDNESDAY"`.
    pub weekday: &'static str,
    /// Day of month, 1–31.
    pub day: u32,
    /// Upper-case month name, e.g. `"DECEMBER"`.
    pub month: &'static str,
    /// Calendar year.
    pub year: i32,
}

const WEEKDAYS: [&str; 7] = [
    "MONDAY",
    "TUESDAY",
    "WEDNESDAY",
    "THURSDAY",
    "FRIDAY",
    "SATURDAY",
    "SUNDAY",
];

const MONTHS: [&str; 12] = [
    "JANUARY",
    "FEBRUARY",
    "MARCH",
    "APRIL",
    "MAY",
    "JUNE",
    "JULY",
    "AUGUST",
    "SEPTEMBER",
    "OCTOBER",
    "NOVEMBER",
    "DECEMBER",
];

/// Splits `local` into display date parts.
#[must_use]
pub fn format_date(local: &DateTime<FixedOffset>) -> DateParts {
    DateParts {
        weekday: WEEKDAYS[local.weekday().num_days_from_monday() as usize % 7],
        day: local.day(),
        month: MONTHS[local.month0() as usize % 12],
        year: local.year(),
    }
}

/// Formats a UTC offset in seconds as `UTC+HH:MM` / `UTC-HH:MM` (`UTC+05:30`, `UTC±00:00` is shown as `UTC+00:00`).
#[must_use]
pub fn format_offset(offset_seconds: i32) -> String {
    let sign = if offset_seconds < 0 { '-' } else { '+' };
    let abs = offset_seconds.unsigned_abs();
    format!("UTC{sign}{:02}:{:02}", abs / 3600, (abs % 3600) / 60)
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32, s: u32, ms: u32) -> DateTime<FixedOffset> {
        FixedOffset::east_opt(0)
            .unwrap()
            .with_ymd_and_hms(2026, 12, 10, h, m, s)
            .unwrap()
            + chrono::TimeDelta::milliseconds(i64::from(ms))
    }

    #[test]
    fn twenty_four_hour_format() {
        let p = format_time(&at(0, 5, 9, 42), TimeFormat::default());
        assert_eq!(p.hours, "00");
        assert_eq!(p.minutes, "05");
        assert_eq!(p.seconds.as_deref(), Some("09"));
        assert_eq!(p.millis, None);
        assert_eq!(p.meridiem, None);
    }

    #[test]
    fn twelve_hour_edges() {
        let f = TimeFormat {
            hour12: true,
            ..TimeFormat::default()
        };
        let midnight = format_time(&at(0, 0, 0, 0), f);
        assert_eq!(
            (midnight.hours.as_str(), midnight.meridiem),
            ("12", Some("AM"))
        );
        let noon = format_time(&at(12, 0, 0, 0), f);
        assert_eq!((noon.hours.as_str(), noon.meridiem), ("12", Some("PM")));
        let one_pm = format_time(&at(13, 0, 0, 0), f);
        assert_eq!((one_pm.hours.as_str(), one_pm.meridiem), ("01", Some("PM")));
        let eleven_pm = format_time(&at(23, 59, 59, 0), f);
        assert_eq!(
            (eleven_pm.hours.as_str(), eleven_pm.meridiem),
            ("11", Some("PM"))
        );
    }

    #[test]
    fn seconds_and_millis_are_optional_and_padded() {
        let f = TimeFormat {
            hour12: false,
            seconds: false,
            millis: true,
        };
        let p = format_time(&at(9, 8, 7, 6), f);
        assert_eq!(p.seconds, None);
        assert_eq!(p.millis.as_deref(), Some("006"));
    }

    #[test]
    fn date_names_are_correct() {
        // 2026-12-10 is a Thursday.
        let d = format_date(&at(0, 0, 0, 0));
        assert_eq!(d.weekday, "THURSDAY");
        assert_eq!(d.month, "DECEMBER");
        assert_eq!((d.day, d.year), (10, 2026));
    }

    #[test]
    fn offsets_format() {
        assert_eq!(format_offset(0), "UTC+00:00");
        assert_eq!(format_offset(19_800), "UTC+05:30");
        assert_eq!(format_offset(-18_000), "UTC-05:00");
        assert_eq!(format_offset(-12_600), "UTC-03:30");
    }
}
