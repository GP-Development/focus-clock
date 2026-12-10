//! Small text formatting helpers for durations and percentages.

use std::time::Duration;

/// `HH:MM:SS` (hours may exceed 24).
#[must_use]
pub fn hms(d: Duration) -> String {
    let s = d.as_secs();
    format!("{:02}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
}

/// Countdown text: `MM:SS` below one hour, `H:MM:SS` from one hour. Rounds **up** to the next whole second, so a
/// running timer shows `00:01` until it really reaches zero and never shows `00:00` while time is left.
#[must_use]
pub fn countdown(d: Duration) -> String {
    let mut s = d.as_secs();
    if d.subsec_nanos() > 0 {
        s += 1;
    }
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// Stopwatch text: `MM:SS.cc` below one hour, `H:MM:SS.cc` from one hour. Truncates to centiseconds (a stopwatch
/// never shows time that has not elapsed yet).
#[must_use]
pub fn stopwatch(d: Duration) -> String {
    let cs = d.as_millis() / 10;
    let (s, cs) = (cs / 100, cs % 100);
    if s >= 3600 {
        format!("{}:{:02}:{:02}.{cs:02}", s / 3600, (s % 3600) / 60, s % 60)
    } else {
        format!("{:02}:{:02}.{cs:02}", s / 60, s % 60)
    }
}

/// `17d 09h` style for long spans.
#[must_use]
pub fn days_hours(d: Duration) -> String {
    let h = d.as_secs() / 3600;
    format!("{}d {:02}h", h / 24, h % 24)
}

/// `62.4%` with one decimal. The input fraction is clamped to `0..=1`.
#[must_use]
pub fn percent(fraction: f64) -> String {
    let f = if fraction.is_finite() {
        fraction.clamp(0.0, 1.0)
    } else {
        0.0
    };
    format!("{:.1}%", f * 100.0)
}

/// Length of a calendar day for display: `24H`, `23H`, `25H`, or `23H30` for odd zones.
#[must_use]
pub fn day_length(d: Duration) -> String {
    let minutes = d.as_secs() / 60;
    let (h, m) = (minutes / 60, minutes % 60);
    if m == 0 {
        format!("{h}H")
    } else {
        format!("{h}H{m:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn countdown_rounds_up_and_switches_to_hours() {
        assert_eq!(countdown(Duration::ZERO), "00:00");
        assert_eq!(countdown(Duration::from_millis(1)), "00:01");
        assert_eq!(countdown(Duration::from_millis(59_001)), "01:00");
        assert_eq!(countdown(Duration::from_secs(25 * 60)), "25:00");
        assert_eq!(countdown(Duration::from_secs(3599)), "59:59");
        assert_eq!(countdown(Duration::from_secs(3600)), "1:00:00");
        assert_eq!(
            countdown(Duration::from_secs(99 * 3600 + 59 * 60 + 59)),
            "99:59:59"
        );
    }

    #[test]
    fn stopwatch_truncates_to_centiseconds() {
        assert_eq!(stopwatch(Duration::ZERO), "00:00.00");
        assert_eq!(stopwatch(Duration::from_millis(9)), "00:00.00");
        assert_eq!(stopwatch(Duration::from_millis(1999)), "00:01.99");
        assert_eq!(stopwatch(Duration::from_millis(61_230)), "01:01.23");
        assert_eq!(stopwatch(Duration::from_millis(3_600_000)), "1:00:00.00");
        assert_eq!(
            stopwatch(Duration::from_millis(
                (99 * 3600 + 59 * 60 + 59) * 1000 + 990
            )),
            "99:59:59.99"
        );
    }

    #[test]
    fn durations() {
        assert_eq!(hms(Duration::from_secs(0)), "00:00:00");
        assert_eq!(
            hms(Duration::from_secs(14 * 3600 + 32 * 60 + 7)),
            "14:32:07"
        );
        assert_eq!(hms(Duration::from_secs(25 * 3600)), "25:00:00");
        assert_eq!(
            days_hours(Duration::from_secs(17 * 86_400 + 9 * 3600 + 59)),
            "17d 09h"
        );
    }

    #[test]
    fn percentages_are_clamped() {
        assert_eq!(percent(0.6243), "62.4%");
        assert_eq!(percent(-1.0), "0.0%");
        assert_eq!(percent(9.0), "100.0%");
        assert_eq!(percent(f64::NAN), "0.0%");
    }

    #[test]
    fn day_lengths() {
        assert_eq!(day_length(Duration::from_secs(24 * 3600)), "24H");
        assert_eq!(day_length(Duration::from_secs(23 * 3600)), "23H");
        assert_eq!(day_length(Duration::from_secs(25 * 3600)), "25H");
        assert_eq!(
            day_length(Duration::from_secs(23 * 3600 + 30 * 60)),
            "23H30"
        );
    }
}
