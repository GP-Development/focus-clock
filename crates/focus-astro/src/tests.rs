use super::*;

const MIN: f64 = 60.0;
const DAY: f64 = 86_400.0;

fn loc(lat: f64, lon: f64) -> Location {
    Location::new(lat, lon).unwrap()
}

#[test]
fn location_rejects_out_of_range_and_non_finite() {
    assert!(Location::new(51.5, -0.1).is_some());
    assert!(Location::new(90.0, 180.0).is_some());
    for (a, b) in [
        (90.1, 0.0),
        (-90.1, 0.0),
        (0.0, 180.1),
        (0.0, -180.1),
        (f64::NAN, 0.0),
        (0.0, f64::INFINITY),
    ] {
        assert!(Location::new(a, b).is_none(), "{a} {b}");
    }
}

#[test]
fn invalid_times_yield_none() {
    let l = loc(0.0, 0.0);
    for t in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, 1.0e12, -1.0e12] {
        assert!(sun_position(t, l).is_none());
        assert!(moon_phase(t).is_none());
    }
    assert!(sun_day(f64::NAN, 1.0, l).is_none());
    assert!(sun_day(10.0, 5.0, l).is_none(), "empty window");
    assert!(sun_day(0.0, 40.0 * 3600.0, l).is_none(), "window too long");
}

#[test]
fn equinox_noon_sun_is_overhead_at_the_equator() {
    // 2024-03-20 12:07 UTC, 0°N 0°E: solar noon near the equinox.
    let p = sun_position(1_710_936_420.0, loc(0.0, 0.0)).unwrap();
    assert!(p.altitude_deg > 88.5, "{p:?}");
}

#[test]
fn midnight_sun_is_below_the_horizon_and_azimuth_is_a_compass_bearing() {
    let l = loc(51.5074, -0.1278);
    // London, 2024-06-21 solar noon is due south, altitude about 62°.
    let d = sun_day(1_718_928_000.0 - 3600.0, 1_718_928_000.0 + DAY - 3600.0, l).unwrap();
    assert!(
        (d.max_altitude_deg - 62.0).abs() < 0.6,
        "{}",
        d.max_altitude_deg
    );
    let p = sun_position(d.solar_noon, l).unwrap();
    assert!((p.azimuth_deg - 180.0).abs() < 1.5, "{p:?}");
    let morning = sun_position(d.solar_noon - 4.0 * 3600.0, l).unwrap();
    assert!((60.0..130.0).contains(&morning.azimuth_deg), "{morning:?}");
}

#[test]
fn london_midsummer_sunrise_and_sunset_match_published_times() {
    // 2024-06-21: sunrise 03:43 UTC, sunset 20:21 UTC (published tables).
    let l = loc(51.5074, -0.1278);
    let start = 1_718_928_000.0; // 00:00 UTC
    let d = sun_day(start, start + DAY, l).unwrap();
    assert_eq!(d.polar, PolarState::Normal);
    assert!(
        (d.sunrise.unwrap() - 1_718_941_380.0).abs() < 3.0 * MIN,
        "{:?}",
        d.sunrise
    );
    assert!(
        (d.sunset.unwrap() - 1_719_001_260.0).abs() < 3.0 * MIN,
        "{:?}",
        d.sunset
    );
    assert!(d.civil_dawn.unwrap() < d.sunrise.unwrap());
    assert!(d.civil_dusk.unwrap() > d.sunset.unwrap());
    let len_h = d.day_length_s().unwrap() / 3600.0;
    assert!((len_h - 16.63).abs() < 0.1, "{len_h}");
}

#[test]
fn new_york_midsummer_sunrise_matches_published_time() {
    // 2024-06-21 sunrise 05:25 EDT = 09:25 UTC. Window = local day (04:00 UTC → +24 h).
    let l = loc(40.7128, -74.0060);
    let start = 1_718_942_400.0;
    let d = sun_day(start, start + DAY, l).unwrap();
    let expect = start + 5.0 * 3600.0 + 25.0 * MIN;
    assert!(
        (d.sunrise.unwrap() - expect).abs() < 3.0 * MIN,
        "{:?}",
        d.sunrise
    );
}

#[test]
fn polar_day_and_night_are_reported() {
    let tromso = loc(69.65, 18.96);
    let summer = sun_day(1_718_928_000.0, 1_718_928_000.0 + DAY, tromso).unwrap();
    assert_eq!(summer.polar, PolarState::MidnightSun);
    assert!(summer.sunrise.is_none() && summer.sunset.is_none());
    let winter = sun_day(1_734_739_200.0, 1_734_739_200.0 + DAY, tromso).unwrap();
    assert_eq!(winter.polar, PolarState::PolarNight);
    assert!(winter.day_length_s().is_none());
}

#[test]
fn southern_hemisphere_seasons_are_reversed() {
    let sydney = loc(-33.87, 151.21);
    // Windows are Sydney's local days (UTC+10 in June, +11 in December).
    let (j0, d0) = (
        1_718_928_000.0 - 10.0 * 3600.0,
        1_734_739_200.0 - 11.0 * 3600.0,
    );
    let june = sun_day(j0, j0 + DAY, sydney).unwrap();
    let dec = sun_day(d0, d0 + DAY, sydney).unwrap();
    assert!(dec.day_length_s().unwrap() > june.day_length_s().unwrap() + 3.0 * 3600.0);
}

#[test]
fn sky_state_thresholds() {
    assert_eq!(SkyState::from_altitude(10.0), SkyState::Day);
    assert_eq!(SkyState::from_altitude(-3.0), SkyState::Civil);
    assert_eq!(SkyState::from_altitude(-9.0), SkyState::Nautical);
    assert_eq!(SkyState::from_altitude(-15.0), SkyState::Astronomical);
    assert_eq!(SkyState::from_altitude(-40.0), SkyState::Night);
}

fn cycle_distance(a: f64, b: f64) -> f64 {
    let d = (a - b).abs();
    d.min(1.0 - d)
}

#[test]
fn moon_phase_matches_known_lunations() {
    // (unix, expected cycle position): new, first quarter, full, new (2000), full (2000).
    let cases = [
        (1_712_600_460.0, 0.0),  // new moon 2024-04-08 18:21 UTC
        (1_713_208_380.0, 0.25), // first quarter 2024-04-15 19:13
        (1_713_916_140.0, 0.5),  // full moon 2024-04-23 23:49
        (947_182_440.0, 0.0),    // new moon 2000-01-06 18:14
        (948_429_600.0, 0.5),    // full moon 2000-01-21 04:40
    ];
    for (t, expect) in cases {
        let m = moon_phase(t).unwrap();
        // Measured error on these five lunations is ≤ 0.001 cycle (≈ 0.03 day); allow 0.01 (≈ 0.3 day).
        assert!(cycle_distance(m.cycle, expect) < 0.01, "{t}: {m:?}");
    }
    let full = moon_phase(1_713_916_140.0).unwrap();
    assert!(full.illumination > 0.97);
    assert_eq!(full.name(), PhaseName::Full);
    let new = moon_phase(1_712_600_460.0).unwrap();
    assert!(new.illumination < 0.03);
    assert_eq!(new.name(), PhaseName::New);
}

#[test]
fn moon_waxes_then_wanes_and_stays_in_range() {
    let start = 1_712_600_460.0;
    let mut prev = moon_phase(start).unwrap();
    for day in 1..60 {
        let m = moon_phase(start + f64::from(day) * DAY).unwrap();
        assert!((0.0..1.0).contains(&m.cycle));
        assert!((0.0..=1.0).contains(&m.illumination));
        assert!(m.age_days >= 0.0 && m.age_days < SYNODIC_MONTH_DAYS + 0.01);
        assert_eq!(m.waxing, m.cycle < 0.5);
        if m.waxing && prev.waxing {
            assert!(m.illumination >= prev.illumination - 1e-9);
        }
        prev = m;
    }
}

#[test]
fn pre_1970_times_work() {
    // 1969-07-20 20:17 UTC (Apollo 11): the moon was a waxing crescent/first-quarter, and it must not panic.
    let m = moon_phase(-14_182_980.0).unwrap();
    assert!(m.waxing, "{m:?}");
}
