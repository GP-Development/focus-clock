//! Property-style tests over **every zone in the bundled tz database** (roadmap M3).
//!
//! No external property-testing crate is used (fewer dependencies — SECURITY.md §4): randomness comes from a
//! fixed-seed generator, so runs are fully deterministic and any failure reproduces exactly.
//!
//! Properties checked for every zone, at (a) every DST/offset transition in 2024–2028 and a window around it, and
//! (b) 150 pseudo-random instants between 1990 and 2060:
//!
//! 1. day and year progress: `elapsed + remaining == length`, fraction in `0..=1`;
//! 2. a local day is between 22 h and 26 h long, a year between 360 and 370 days;
//! 3. the UTC offset stays in `-12:00..=+14:00`;
//! 4. one real second later, day-elapsed grew by exactly one second unless the local day rolled over;
//! 5. world-clock rows: `delta == zone offset - home offset`, day shift within ±2, time fields in range;
//! 6. `snapshot_at(t).utc == t` (no silent re-interpretation of the instant).
#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::Arc;
use std::time::Duration;

use focus_core::{ClockEngine, ClockZone, ManualTimeSource, TimeFormat, WorldClock, WorldSpec};
use jiff::tz::TimeZone;
use jiff::{SignedDuration, Timestamp};

/// Deterministic xorshift64* generator (not for security; only to spread test instants).
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    fn range(&mut self, lo: i64, hi: i64) -> i64 {
        lo + i64::try_from(self.next() % u64::try_from(hi - lo).unwrap()).unwrap()
    }
}

fn zone_names() -> Vec<String> {
    jiff::tz::db().available().map(|n| n.to_string()).collect()
}

fn ts(s: &str) -> Timestamp {
    s.parse().unwrap()
}

fn engine(zone: ClockZone) -> ClockEngine {
    ClockEngine::new(
        Arc::new(ManualTimeSource::new(ts("2026-01-01T00:00:00Z"))),
        zone,
    )
}

fn check_instant(name: &str, e: &ClockEngine, t: Timestamp) {
    let s = e.snapshot_at(t);
    let ctx = format!("{name} @ {t}");
    assert_eq!(s.utc, t, "{ctx}");
    for (what, p) in [("day", &s.day), ("year", &s.year)] {
        assert_eq!(
            p.elapsed + p.remaining,
            p.length,
            "{ctx}: {what} elapsed+remaining"
        );
        assert!(
            (0.0..=1.0).contains(&p.fraction),
            "{ctx}: {what} fraction {}",
            p.fraction
        );
    }
    let hours = s.day.length.as_secs_f64() / 3600.0;
    assert!(
        (22.0..=26.0).contains(&hours),
        "{ctx}: day length {hours} h"
    );
    let days = s.year.length.as_secs_f64() / 86_400.0;
    assert!(
        (360.0..=370.0).contains(&days),
        "{ctx}: year length {days} d"
    );
    assert!(
        (-12 * 3600..=14 * 3600).contains(&s.offset_seconds),
        "{ctx}: offset {}",
        s.offset_seconds
    );
    assert!((1..=366).contains(&s.day_of_year), "{ctx}");
    assert!((1..=53).contains(&s.iso_week), "{ctx}");
    let parts = s.time_parts(TimeFormat::default());
    assert!(parts.hours.parse::<u32>().unwrap() < 24, "{ctx}");
    assert!(parts.minutes.parse::<u32>().unwrap() < 60, "{ctx}");
    assert!(parts.seconds.unwrap().parse::<u32>().unwrap() < 60, "{ctx}");

    // Property 4: stepping one real second forward.
    let next = e.snapshot_at(t.checked_add(SignedDuration::from_secs(1)).unwrap());
    if next.local.date() == s.local.date() {
        assert_eq!(
            next.day.elapsed,
            s.day.elapsed + Duration::from_secs(1),
            "{ctx}: day progress must advance by exactly the real time that passed"
        );
        assert_eq!(next.day.length, s.day.length, "{ctx}");
    }
}

#[test]
fn bundled_database_is_populated() {
    let names = zone_names();
    assert!(names.len() > 300, "only {} zones", names.len());
    for must in [
        "Europe/London",
        "America/New_York",
        "Australia/Lord_Howe",
        "Asia/Kolkata",
        "Pacific/Auckland",
    ] {
        assert!(names.iter().any(|n| n == must), "{must} missing");
    }
}

#[test]
fn invariants_hold_around_every_transition_of_every_zone() {
    let end = ts("2028-01-01T00:00:00Z");
    let mut checked = 0usize;
    for name in zone_names() {
        let tz = TimeZone::get(&name).unwrap();
        let e = engine(ClockZone::Iana(tz.clone()));
        let mut at = ts("2024-01-01T00:00:00Z");
        for tr in tz.following(at) {
            let t = tr.timestamp();
            if t > end {
                break;
            }
            for off in [-3600, -2, -1, 0, 1, 2, 3600, 7200] {
                check_instant(
                    &name,
                    &e,
                    t.checked_add(SignedDuration::from_secs(off)).unwrap(),
                );
                checked += 1;
            }
            at = t;
        }
        let _ = at;
    }
    assert!(
        checked > 1000,
        "suspiciously few transitions checked: {checked}"
    );
}

#[test]
fn invariants_hold_at_random_instants_in_every_zone() {
    let mut rng = Rng(0x00C0_FFEE_D00D_F00D);
    let (lo, hi) = (
        ts("1990-01-01T00:00:00Z").as_second(),
        ts("2060-01-01T00:00:00Z").as_second(),
    );
    for name in zone_names() {
        let e = engine(ClockZone::iana(&name).unwrap());
        for _ in 0..150 {
            let t = Timestamp::from_second(rng.range(lo, hi)).unwrap();
            check_instant(&name, &e, t);
        }
    }
}

#[test]
fn world_rows_are_consistent_for_every_pair_of_sampled_zones() {
    let names = zone_names();
    let specs: Vec<WorldSpec> = names
        .iter()
        .take(12)
        .map(|n| WorldSpec {
            label: n.clone(),
            zone: n.clone(),
        })
        .collect();
    let (world, unknown) = WorldClock::new(&specs);
    assert!(unknown.is_empty());
    let mut rng = Rng(42);
    let (lo, hi) = (
        ts("2000-01-01T00:00:00Z").as_second(),
        ts("2050-01-01T00:00:00Z").as_second(),
    );
    for home_name in &names {
        let home = ClockZone::iana(home_name).unwrap();
        for _ in 0..5 {
            let t = Timestamp::from_second(rng.range(lo, hi)).unwrap();
            let home_off = engine(home.clone()).snapshot_at(t).offset_seconds;
            for row in world.rows(t, &home, TimeFormat::default()) {
                let ctx = format!("{} vs home {home_name} @ {t}", row.zone_name);
                assert_eq!(row.delta_seconds, row.offset_seconds - home_off, "{ctx}");
                assert!(
                    (-2..=2).contains(&row.day_shift),
                    "{ctx}: day shift {}",
                    row.day_shift
                );
                assert!(row.time.hours.parse::<u32>().unwrap() < 24, "{ctx}");
                assert!(!row.delta_label.is_empty(), "{ctx}");
                // Same offset ⇒ same calendar day.
                if row.delta_seconds == 0 {
                    assert_eq!(row.day_shift, 0, "{ctx}");
                }
            }
        }
    }
}

#[test]
fn every_zone_name_round_trips_through_the_config_name_validator_shape() {
    // The config layer accepts only [A-Za-z0-9/_+-] up to 64 bytes (see focus-config::state). Every real zone name
    // must pass that filter, otherwise a legitimate zone would be rejected.
    for name in zone_names() {
        assert!(name.len() <= 64, "{name}");
        assert!(
            name.bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'/' | b'_' | b'-' | b'+')),
            "{name}"
        );
    }
}
