//! The SKY page's data: where the sun is, today's sun events in the display zone, and the moon's phase.
//!
//! Pure maths lives in `focus-astro`; this module adds what needs the time model — the local day's real start and
//! end (DST-aware, from [`ClockSnapshot::day`]) and formatting event times in the display zone. The observer's
//! position is manual input only (ADR-0012): nothing here, or anywhere in the app, discovers a location.

use focus_astro::{Location, SunDay, moon_phase, sun_day, sun_position};
pub use focus_astro::{MoonPhase, PhaseName, PolarState, SkyState, SunPosition};
use jiff::Timestamp;

use crate::engine::ClockSnapshot;
use crate::format::{TimeFormat, TimeParts, format_time};

/// Samples in [`SkyReport::curve`] (every quarter of an hour of a 24 h day, both ends included).
pub const CURVE_POINTS: usize = 97;

/// A validated observer position and its display name.
#[derive(Debug, Clone, PartialEq)]
pub struct Observer {
    /// Display name (already sanitised by the config layer).
    pub name: String,
    /// The position.
    pub location: Location,
}

impl Observer {
    /// Builds an observer; `None` for an out-of-range or non-finite position.
    #[must_use]
    pub fn new(name: &str, latitude: f64, longitude: f64) -> Option<Self> {
        Some(Self {
            name: name.chars().take(32).collect(),
            location: Location::new(latitude, longitude)?,
        })
    }
}

/// The next sun event after now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NextEvent {
    /// `SUNRISE`, `SUNSET`, `CIVIL DAWN` or `CIVIL DUSK`.
    pub label: &'static str,
    /// Seconds from now.
    pub in_seconds: u64,
}

/// Everything the SKY page shows.
#[derive(Debug, Clone, PartialEq)]
pub struct SkyReport {
    /// Observer name.
    pub name: String,
    /// Latitude, degrees.
    pub latitude: f64,
    /// Longitude, degrees.
    pub longitude: f64,
    /// The sun right now.
    pub sun: SunPosition,
    /// Twilight classification right now.
    pub state: SkyState,
    /// Sunrise in the display zone, if the sun rises today.
    pub sunrise: Option<TimeParts>,
    /// Sunset in the display zone, if the sun sets today.
    pub sunset: Option<TimeParts>,
    /// Civil dawn (sun at −6°).
    pub civil_dawn: Option<TimeParts>,
    /// Civil dusk (sun at −6°).
    pub civil_dusk: Option<TimeParts>,
    /// Solar noon (sun's highest point) in the display zone.
    pub solar_noon: TimeParts,
    /// Highest altitude today, degrees.
    pub max_altitude_deg: f64,
    /// Length of the day, e.g. `16H 38M`, or `—` when the sun does not both rise and set.
    pub day_length: String,
    /// Polar day/night flag.
    pub polar: PolarState,
    /// Next sun event today, if any remain.
    pub next: Option<NextEvent>,
    /// Sun altitude (degrees) at [`CURVE_POINTS`] evenly spaced instants across the local day.
    pub curve: Vec<f32>,
    /// How far through the local day we are, `0.0..=1.0` (position of the "now" marker on the curve).
    pub day_fraction: f32,
    /// Fractions `0.0..=1.0` of the day at which sunrise and sunset fall, for shading the curve.
    pub rise_fraction: Option<f32>,
    /// See [`Self::rise_fraction`].
    pub set_fraction: Option<f32>,
    /// The moon.
    pub moon: MoonPhase,
}

fn unix(ts: Timestamp) -> f64 {
    ts.as_second() as f64
}

fn at(snap: &ClockSnapshot, unix_s: f64, fmt: TimeFormat) -> Option<TimeParts> {
    let ts = Timestamp::from_second(unix_s.round() as i64).ok()?;
    let local = ts.to_zoned_datetime(snap.local.time_zone().clone());
    Some(format_time(local.time(), fmt))
}

fn day_length(day: &SunDay) -> String {
    match day.day_length_s() {
        Some(s) => {
            let minutes = (s / 60.0).round() as u64;
            format!("{}H {:02}M", minutes / 60, minutes % 60)
        }
        None => match day.polar {
            PolarState::MidnightSun => "24H (MIDNIGHT SUN)".to_owned(),
            PolarState::PolarNight => "0H (POLAR NIGHT)".to_owned(),
            PolarState::Normal => "—".to_owned(),
        },
    }
}

impl SkyReport {
    /// Computes the report for the local day containing `snap`. `None` only if the time is out of the supported
    /// range or the day's boundaries are degenerate (never in practice).
    #[must_use]
    pub fn compute(snap: &ClockSnapshot, observer: &Observer, fmt: TimeFormat) -> Option<Self> {
        let now = unix(snap.utc);
        let start = now - snap.day.elapsed.as_secs_f64();
        let end = now + snap.day.remaining.as_secs_f64();
        let loc = observer.location;
        let sun = sun_position(now, loc)?;
        let day = sun_day(start, end, loc)?;
        let moon = moon_phase(now)?;

        let length = end - start;
        let frac = |t: f64| ((t - start) / length).clamp(0.0, 1.0) as f32;
        let mut curve = Vec::with_capacity(CURVE_POINTS);
        for i in 0..CURVE_POINTS {
            let t = start + length * (i as f64 / (CURVE_POINTS - 1) as f64);
            curve.push(sun_position(t, loc).map_or(-90.0, |p| p.altitude_deg as f32));
        }

        let candidates = [
            ("SUNRISE", day.sunrise),
            ("SUNSET", day.sunset),
            ("CIVIL DAWN", day.civil_dawn),
            ("CIVIL DUSK", day.civil_dusk),
        ];
        let next = candidates
            .iter()
            .filter_map(|(label, t)| t.filter(|t| *t > now).map(|t| (*label, t)))
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(label, t)| NextEvent {
                label,
                in_seconds: (t - now).max(0.0).round() as u64,
            });
        let fmt_opt = |t: Option<f64>| t.and_then(|t| at(snap, t, fmt));

        Some(Self {
            name: observer.name.clone(),
            latitude: loc.latitude(),
            longitude: loc.longitude(),
            state: SkyState::from_altitude(sun.altitude_deg),
            sun,
            sunrise: fmt_opt(day.sunrise),
            sunset: fmt_opt(day.sunset),
            civil_dawn: fmt_opt(day.civil_dawn),
            civil_dusk: fmt_opt(day.civil_dusk),
            solar_noon: at(snap, day.solar_noon, fmt)?,
            max_altitude_deg: day.max_altitude_deg,
            day_length: day_length(&day),
            polar: day.polar,
            next,
            curve,
            day_fraction: snap.day.fraction as f32,
            rise_fraction: day.sunrise.map(frac),
            set_fraction: day.sunset.map(frac),
            moon,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::{ClockEngine, ClockZone};
    use crate::source::ManualTimeSource;
    use std::sync::Arc;

    const FMT: TimeFormat = TimeFormat {
        hour12: false,
        seconds: false,
        millis: false,
    };

    fn snap(zone: &str, utc: &str) -> ClockSnapshot {
        let src = Arc::new(ManualTimeSource::new(utc.parse().unwrap()));
        ClockEngine::new(src, ClockZone::iana(zone).unwrap()).snapshot()
    }

    fn london() -> Observer {
        Observer::new("LONDON", 51.5074, -0.1278).unwrap()
    }

    #[test]
    fn london_midsummer_events_are_in_local_time() {
        // Published: sunrise 04:43 BST, sunset 21:21 BST.
        let s = snap("Europe/London", "2024-06-21T12:00:00Z");
        let r = SkyReport::compute(&s, &london(), FMT).unwrap();
        let (rise, set) = (r.sunrise.clone().unwrap(), r.sunset.clone().unwrap());
        assert_eq!(rise.hours, "04");
        assert!(
            ["41", "42", "43", "44", "45"].contains(&rise.minutes.as_str()),
            "{rise:?}"
        );
        assert_eq!(set.hours, "21");
        assert!(
            ["19", "20", "21", "22", "23"].contains(&set.minutes.as_str()),
            "{set:?}"
        );
        assert!(r.day_length.starts_with("16H"), "{}", r.day_length);
        assert_eq!(r.state, SkyState::Day);
        assert_eq!(r.curve.len(), CURVE_POINTS);
        assert!((r.day_fraction - 0.5).abs() < 0.05);
        assert!(r.sunrise.is_some() && r.rise_fraction.unwrap() < r.set_fraction.unwrap());
    }

    #[test]
    fn next_event_counts_down_to_sunset_in_the_afternoon() {
        let s = snap("Europe/London", "2024-06-21T18:00:00Z");
        let r = SkyReport::compute(&s, &london(), FMT).unwrap();
        let n = r.next.unwrap();
        assert_eq!(n.label, "SUNSET");
        // Sunset ≈ 20:21 UTC → about 2 h 20 m away.
        assert!((7_800..=9_000).contains(&n.in_seconds), "{}", n.in_seconds);
    }

    #[test]
    fn after_dusk_there_is_no_next_event_today() {
        let s = snap("Europe/London", "2024-12-21T23:30:00Z");
        let r = SkyReport::compute(&s, &london(), FMT).unwrap();
        assert!(r.next.is_none());
        assert_eq!(r.state, SkyState::Night);
    }

    #[test]
    fn dst_transition_days_use_their_real_length() {
        // 2024-03-31 is 23 h in London; 2024-10-27 is 25 h. Both must produce a full report and a monotone fraction.
        for utc in ["2024-03-31T12:00:00Z", "2024-10-27T12:00:00Z"] {
            let s = snap("Europe/London", utc);
            let r = SkyReport::compute(&s, &london(), FMT).unwrap();
            assert!(r.sunrise.is_some() && r.sunset.is_some(), "{utc}");
            assert!((0.0..=1.0).contains(&r.day_fraction));
        }
    }

    #[test]
    fn polar_regions_report_midnight_sun_and_polar_night() {
        let tromso = Observer::new("TROMSO", 69.65, 18.96).unwrap();
        let summer =
            SkyReport::compute(&snap("Europe/Oslo", "2024-06-21T12:00:00Z"), &tromso, FMT).unwrap();
        assert_eq!(summer.polar, PolarState::MidnightSun);
        assert!(summer.sunrise.is_none());
        assert!(summer.day_length.contains("MIDNIGHT"));
        let winter =
            SkyReport::compute(&snap("Europe/Oslo", "2024-12-21T12:00:00Z"), &tromso, FMT).unwrap();
        assert_eq!(winter.polar, PolarState::PolarNight);
    }

    #[test]
    fn observer_rejects_bad_coordinates_and_caps_the_name() {
        assert!(Observer::new("X", 91.0, 0.0).is_none());
        assert!(Observer::new("X", f64::NAN, 0.0).is_none());
        assert_eq!(
            Observer::new(&"A".repeat(100), 0.0, 0.0)
                .unwrap()
                .name
                .len(),
            32
        );
    }
}
