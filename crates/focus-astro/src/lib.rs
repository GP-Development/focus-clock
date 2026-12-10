//! # focus-astro
//!
//! Low-precision astronomy for Focus Clock (ADR-0012): where the sun is, when it rises and sets, and what phase the
//! moon is in. Pure maths on `f64` Unix seconds — **no dependencies, no I/O, no clock access, no `unsafe`** — so it is
//! deterministic and trivially testable.
//!
//! Accuracy (Meeus, *Astronomical Algorithms*, low-precision series; NOAA solar equations): sun altitude/azimuth
//! within ~0.01°, sunrise/sunset within about a minute for latitudes below ~65° (degrading towards the poles),
//! moon phase within ~0.3 day of the published times for the five lunations checked in the tests. This is a clock, not an ephemeris.
//!
//! Every public function validates its inputs: non-finite or absurd times yield `None`, coordinates are range-checked
//! by [`Location::new`].

use std::f64::consts::PI;

/// Mean length of the synodic month in days.
pub const SYNODIC_MONTH_DAYS: f64 = 29.530_588_853;
/// Altitude of the sun's centre at sunrise/sunset: refraction (34′) plus the solar radius (16′).
pub const SUNRISE_ALTITUDE_DEG: f64 = -0.833;
/// Altitude of the sun's centre at civil dawn/dusk.
pub const CIVIL_TWILIGHT_DEG: f64 = -6.0;
/// Largest |Unix time| accepted (±~3000 years): beyond this the polynomial series are meaningless.
const MAX_ABS_UNIX_S: f64 = 1.0e11;
/// Search step for horizon crossings, in seconds.
const SCAN_STEP_S: f64 = 60.0;
/// Longest window [`sun_day`] scans, in seconds (a 25 h DST day plus slack).
const MAX_WINDOW_S: f64 = 27.0 * 3600.0;

/// A point on Earth, validated.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Location {
    latitude: f64,
    longitude: f64,
}

impl Location {
    /// Builds a location from degrees (north and east positive). `None` unless both are finite and in range
    /// (`-90..=90`, `-180..=180`).
    #[must_use]
    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        let ok = latitude.is_finite()
            && longitude.is_finite()
            && (-90.0..=90.0).contains(&latitude)
            && (-180.0..=180.0).contains(&longitude);
        ok.then_some(Self {
            latitude,
            longitude,
        })
    }

    /// Latitude in degrees, north positive.
    #[must_use]
    pub fn latitude(self) -> f64 {
        self.latitude
    }

    /// Longitude in degrees, east positive.
    #[must_use]
    pub fn longitude(self) -> f64 {
        self.longitude
    }
}

/// The sun as seen from a location.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunPosition {
    /// Geometric altitude of the sun's centre above the horizon, degrees (negative = below).
    pub altitude_deg: f64,
    /// Azimuth in degrees clockwise from north (`0` N, `90` E, `180` S, `270` W).
    pub azimuth_deg: f64,
}

/// Coarse state of the sky from the sun's altitude.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkyState {
    /// Sun above the sunrise/sunset altitude.
    Day,
    /// Between sunrise altitude and −6° (civil twilight).
    Civil,
    /// Between −6° and −12° (nautical twilight).
    Nautical,
    /// Between −12° and −18° (astronomical twilight).
    Astronomical,
    /// Below −18°.
    Night,
}

impl SkyState {
    /// Classifies a sun altitude in degrees.
    #[must_use]
    pub fn from_altitude(alt: f64) -> Self {
        if alt > SUNRISE_ALTITUDE_DEG {
            Self::Day
        } else if alt > CIVIL_TWILIGHT_DEG {
            Self::Civil
        } else if alt > -12.0 {
            Self::Nautical
        } else if alt > -18.0 {
            Self::Astronomical
        } else {
            Self::Night
        }
    }

    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Day => "DAY",
            Self::Civil => "CIVIL TWILIGHT",
            Self::Nautical => "NAUTICAL TWILIGHT",
            Self::Astronomical => "ASTRONOMICAL TWILIGHT",
            Self::Night => "NIGHT",
        }
    }
}

fn valid_time(t: f64) -> bool {
    t.is_finite() && t.abs() <= MAX_ABS_UNIX_S
}

/// Julian centuries since J2000.0 for Unix seconds (UT ≈ TT here; the ~1-minute difference is below our accuracy).
fn julian_centuries(unix_s: f64) -> f64 {
    let jd = unix_s / 86_400.0 + 2_440_587.5;
    (jd - 2_451_545.0) / 36_525.0
}

fn rad(deg: f64) -> f64 {
    deg * PI / 180.0
}

fn deg(rad: f64) -> f64 {
    rad * 180.0 / PI
}

fn wrap360(d: f64) -> f64 {
    d.rem_euclid(360.0)
}

/// Sun's apparent right ascension and declination in degrees, plus Julian centuries.
fn sun_equatorial(t: f64) -> (f64, f64) {
    let l0 = 280.466_46 + 36_000.769_83 * t;
    let m = rad(357.529_11 + 35_999.050_29 * t);
    let c = (1.914_602 - 0.004_817 * t) * m.sin()
        + (0.019_993 - 0.000_101 * t) * (2.0 * m).sin()
        + 0.000_289 * (3.0 * m).sin();
    let omega = rad(125.04 - 1_934.136 * t);
    let lambda = rad(l0 + c - 0.005_69 - 0.004_78 * omega.sin());
    let eps = rad(23.439_291 - 0.013_004_2 * t + 0.002_56 * omega.cos());
    let ra = (eps.cos() * lambda.sin()).atan2(lambda.cos());
    let dec = (eps.sin() * lambda.sin()).asin();
    (wrap360(deg(ra)), deg(dec))
}

/// Sun position at `unix_s` for `loc`. `None` for a non-finite or out-of-range time.
#[must_use]
pub fn sun_position(unix_s: f64, loc: Location) -> Option<SunPosition> {
    if !valid_time(unix_s) {
        return None;
    }
    let t = julian_centuries(unix_s);
    let (ra, dec) = sun_equatorial(t);
    let d = unix_s / 86_400.0 + 2_440_587.5 - 2_451_545.0;
    let gmst = 280.460_618_37 + 360.985_647_366_29 * d + 0.000_387_933 * t * t;
    let h = rad(wrap360(gmst + loc.longitude - ra));
    let (phi, dec) = (rad(loc.latitude), rad(dec));
    let sin_alt = phi.sin() * dec.sin() + phi.cos() * dec.cos() * h.cos();
    let alt = sin_alt.clamp(-1.0, 1.0).asin();
    let az = h.sin().atan2(h.cos() * phi.sin() - dec.tan() * phi.cos());
    Some(SunPosition {
        altitude_deg: deg(alt),
        azimuth_deg: wrap360(deg(az) + 180.0),
    })
}

/// Whether the sun stays on one side of the horizon for the whole scanned window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PolarState {
    /// Sun rises and sets in the window (or at least crosses a threshold).
    Normal,
    /// Sun never sets in the window (midnight sun).
    MidnightSun,
    /// Sun never rises in the window (polar night).
    PolarNight,
}

/// Sun events inside a time window (normally one local day). Times are Unix seconds.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SunDay {
    /// First crossing upwards through the sunrise altitude.
    pub sunrise: Option<f64>,
    /// First crossing downwards through the sunrise altitude.
    pub sunset: Option<f64>,
    /// First crossing upwards through −6°.
    pub civil_dawn: Option<f64>,
    /// First crossing downwards through −6°.
    pub civil_dusk: Option<f64>,
    /// Time of the sun's highest altitude in the window.
    pub solar_noon: f64,
    /// That highest altitude, degrees.
    pub max_altitude_deg: f64,
    /// Polar classification.
    pub polar: PolarState,
}

impl SunDay {
    /// Time between sunrise and sunset in seconds, when both exist and sunset follows sunrise.
    #[must_use]
    pub fn day_length_s(&self) -> Option<f64> {
        match (self.sunrise, self.sunset) {
            (Some(r), Some(s)) if s > r => Some(s - r),
            _ => None,
        }
    }
}

fn altitude(t: f64, loc: Location) -> f64 {
    sun_position(t, loc).map_or(f64::NEG_INFINITY, |p| p.altitude_deg)
}

/// Finds the first crossing of `threshold` in `[start, end]`: `(rising, falling)`.
fn crossings(start: f64, end: f64, loc: Location, threshold: f64) -> (Option<f64>, Option<f64>) {
    let (mut rising, mut falling) = (None, None);
    let mut prev_t = start;
    let mut prev_a = altitude(start, loc) - threshold;
    let mut t = start;
    while t < end && (rising.is_none() || falling.is_none()) {
        t = (t + SCAN_STEP_S).min(end);
        let a = altitude(t, loc) - threshold;
        if (prev_a <= 0.0) != (a <= 0.0) {
            let up = a > 0.0;
            let slot = if up { &mut rising } else { &mut falling };
            if slot.is_none() {
                *slot = Some(bisect(prev_t, t, loc, threshold, up));
            }
        }
        prev_t = t;
        prev_a = a;
    }
    (rising, falling)
}

fn bisect(mut lo: f64, mut hi: f64, loc: Location, threshold: f64, rising: bool) -> f64 {
    for _ in 0..20 {
        let mid = 0.5 * (lo + hi);
        let above = altitude(mid, loc) > threshold;
        if above == rising {
            hi = mid;
        } else {
            lo = mid;
        }
    }
    0.5 * (lo + hi)
}

/// Sun events in `[start_s, end_s]` (Unix seconds; normally local midnight to next local midnight).
///
/// `None` if the times are invalid, the window is empty, or longer than 27 hours (callers pass one civil day).
/// Handles polar day/night: no crossing → `sunrise`/`sunset` are `None` and [`SunDay::polar`] says why.
#[must_use]
pub fn sun_day(start_s: f64, end_s: f64, loc: Location) -> Option<SunDay> {
    if !valid_time(start_s)
        || !valid_time(end_s)
        || end_s <= start_s
        || end_s - start_s > MAX_WINDOW_S
    {
        return None;
    }
    let (sunrise, sunset) = crossings(start_s, end_s, loc, SUNRISE_ALTITUDE_DEG);
    let (civil_dawn, civil_dusk) = crossings(start_s, end_s, loc, CIVIL_TWILIGHT_DEG);

    // Highest point: coarse scan, then golden-section refinement around the best sample.
    let (mut best_t, mut best_a) = (start_s, altitude(start_s, loc));
    let mut t = start_s;
    while t < end_s {
        t = (t + SCAN_STEP_S * 5.0).min(end_s);
        let a = altitude(t, loc);
        if a > best_a {
            (best_t, best_a) = (t, a);
        }
    }
    let (mut lo, mut hi) = (
        (best_t - SCAN_STEP_S * 5.0).max(start_s),
        (best_t + SCAN_STEP_S * 5.0).min(end_s),
    );
    for _ in 0..30 {
        let (m1, m2) = (lo + (hi - lo) / 3.0, hi - (hi - lo) / 3.0);
        if altitude(m1, loc) < altitude(m2, loc) {
            lo = m1;
        } else {
            hi = m2;
        }
    }
    let solar_noon = 0.5 * (lo + hi);
    let max_altitude_deg = altitude(solar_noon, loc);

    let polar = if sunrise.is_none() && sunset.is_none() {
        if altitude(start_s, loc) > SUNRISE_ALTITUDE_DEG {
            PolarState::MidnightSun
        } else {
            PolarState::PolarNight
        }
    } else {
        PolarState::Normal
    };
    Some(SunDay {
        sunrise,
        sunset,
        civil_dawn,
        civil_dusk,
        solar_noon,
        max_altitude_deg,
        polar,
    })
}

/// Eight conventional moon phases.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhaseName {
    /// New moon.
    New,
    /// Waxing crescent.
    WaxingCrescent,
    /// First quarter.
    FirstQuarter,
    /// Waxing gibbous.
    WaxingGibbous,
    /// Full moon.
    Full,
    /// Waning gibbous.
    WaningGibbous,
    /// Last quarter.
    LastQuarter,
    /// Waning crescent.
    WaningCrescent,
}

impl PhaseName {
    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::New => "NEW MOON",
            Self::WaxingCrescent => "WAXING CRESCENT",
            Self::FirstQuarter => "FIRST QUARTER",
            Self::WaxingGibbous => "WAXING GIBBOUS",
            Self::Full => "FULL MOON",
            Self::WaningGibbous => "WANING GIBBOUS",
            Self::LastQuarter => "LAST QUARTER",
            Self::WaningCrescent => "WANING CRESCENT",
        }
    }
}

/// The moon's phase.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MoonPhase {
    /// Position in the lunar cycle `0.0..1.0` (`0` new, `0.25` first quarter, `0.5` full, `0.75` last quarter).
    pub cycle: f64,
    /// Illuminated fraction of the disc `0.0..=1.0`.
    pub illumination: f64,
    /// Approximate age in days since new moon.
    pub age_days: f64,
    /// Whether the moon is waxing (growing).
    pub waxing: bool,
}

impl MoonPhase {
    /// The named phase (each of the four principal phases owns ±1/16 of the cycle).
    #[must_use]
    pub fn name(&self) -> PhaseName {
        // Eighths, centred on the principal phases.
        match ((self.cycle * 8.0 + 0.5).floor() as i64).rem_euclid(8) {
            0 => PhaseName::New,
            1 => PhaseName::WaxingCrescent,
            2 => PhaseName::FirstQuarter,
            3 => PhaseName::WaxingGibbous,
            4 => PhaseName::Full,
            5 => PhaseName::WaningGibbous,
            6 => PhaseName::LastQuarter,
            _ => PhaseName::WaningCrescent,
        }
    }
}

/// Moon phase at `unix_s` (Meeus ch. 48, truncated series). `None` for an invalid time.
#[must_use]
pub fn moon_phase(unix_s: f64) -> Option<MoonPhase> {
    if !valid_time(unix_s) {
        return None;
    }
    let t = julian_centuries(unix_s);
    let d = rad(wrap360(297.850_192_1 + 445_267.111_403_4 * t));
    let m = rad(wrap360(357.529_109_2 + 35_999.050_290_9 * t));
    let mp = rad(wrap360(134.963_396_4 + 477_198.867_505_5 * t));
    // Elongation of the moon from the sun, 0..360 (0 = new, 180 = full): mean elongation plus the main periodic
    // corrections of Meeus ch. 48.
    let elong = wrap360(
        deg(d) + 6.289 * mp.sin() - 2.100 * m.sin()
            + 1.274 * (2.0 * d - mp).sin()
            + 0.658 * (2.0 * d).sin()
            + 0.214 * (2.0 * mp).sin()
            + 0.110 * d.sin(),
    );
    let illumination = ((1.0 - rad(elong).cos()) / 2.0).clamp(0.0, 1.0);
    let cycle = elong / 360.0;
    Some(MoonPhase {
        cycle,
        illumination,
        age_days: cycle * SYNODIC_MONTH_DAYS,
        waxing: cycle < 0.5,
    })
}

#[cfg(test)]
mod tests;
