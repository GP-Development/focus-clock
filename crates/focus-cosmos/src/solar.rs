//! The Solar System: bodies, their motions and orbit paths.
//!
//! * Planets — **VSOP87A** (`vsop87` crate; pure Rust, heliocentric J2000 ecliptic rectangular, AU).
//! * Moon — Meeus ch. 47 truncated series (≈ 0.05° / a few hundred km).
//! * Major moons of Mars…Neptune and Pluto's Charon — real orbital radius and period on a circular orbit, with a
//!   **schematic** starting phase (labelled so on screen: their true phase would need per-moon ephemerides).
//! * Dwarf planets, Sedna, Halley — Kepler orbits from **approximate, hand-entered** elements (labelled
//!   `APPROXIMATE`; replaced by authoritative JPL elements when the optional online layer is enabled, ADR-0014).
//!
//! All positions leave this module in the world frame (Sun-centred, J2000 equatorial, parsecs).

use glam::DVec3;

use crate::coords::{AU_PC, JD_J2000, KM_PER_AU, ecliptic_to_equatorial};

/// What an object is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BodyKind {
    /// The Sun.
    Star,
    /// One of the eight planets.
    Planet,
    /// A dwarf planet.
    DwarfPlanet,
    /// A natural satellite.
    Moon,
    /// A comet or other small body.
    SmallBody,
}

impl BodyKind {
    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Star => "STAR",
            Self::Planet => "PLANET",
            Self::DwarfPlanet => "DWARF PLANET",
            Self::Moon => "MOON",
            Self::SmallBody => "COMET / SMALL BODY",
        }
    }
}

/// How trustworthy an object's position is (shown on its info card; ADR-0013).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Provenance {
    /// A real catalogue entry (position and, where present, distance).
    Catalogue,
    /// Computed from a published ephemeris theory.
    Computed,
    /// Hand-entered published values; shape correct, position along the orbit approximate.
    Approximate,
    /// Real orbit size and period, but the starting phase is invented for display.
    Schematic,
    /// Generated from a statistical model; **not** a real individual object.
    Procedural,
    /// Fetched from an online archive (optional layer, ADR-0014).
    Online,
}

impl Provenance {
    /// Upper-case label for the info card.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Catalogue => "CATALOGUE DATA",
            Self::Computed => "COMPUTED EPHEMERIS",
            Self::Approximate => "APPROXIMATE ELEMENTS",
            Self::Schematic => "SCHEMATIC PHASE",
            Self::Procedural => "PROCEDURAL — NOT A REAL OBJECT",
            Self::Online => "ONLINE ARCHIVE DATA",
        }
    }
}

/// The eight planets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Planet {
    /// Mercury.
    Mercury,
    /// Venus.
    Venus,
    /// Earth (not the Earth–Moon barycentre).
    Earth,
    /// Mars.
    Mars,
    /// Jupiter.
    Jupiter,
    /// Saturn.
    Saturn,
    /// Uranus.
    Uranus,
    /// Neptune.
    Neptune,
}

impl Planet {
    /// Heliocentric position in AU, ecliptic J2000.
    fn ecliptic_au(self, jd: f64) -> DVec3 {
        use vsop87::vsop87a as v;
        let c = match self {
            Self::Mercury => v::mercury(jd),
            Self::Venus => v::venus(jd),
            Self::Earth => v::earth(jd),
            Self::Mars => v::mars(jd),
            Self::Jupiter => v::jupiter(jd),
            Self::Saturn => v::saturn(jd),
            Self::Uranus => v::uranus(jd),
            Self::Neptune => v::neptune(jd),
        };
        DVec3::new(c.x, c.y, c.z)
    }

    /// Sidereal orbital period in days.
    fn period_days(self) -> f64 {
        match self {
            Self::Mercury => 87.969,
            Self::Venus => 224.701,
            Self::Earth => 365.256,
            Self::Mars => 686.980,
            Self::Jupiter => 4_332.589,
            Self::Saturn => 10_759.22,
            Self::Uranus => 30_688.5,
            Self::Neptune => 60_182.0,
        }
    }
}

/// Heliocentric ecliptic-J2000 Kepler elements.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Elements {
    /// Semi-major axis, AU.
    pub a_au: f64,
    /// Eccentricity (`0 ≤ e < 1`).
    pub e: f64,
    /// Inclination, degrees.
    pub incl_deg: f64,
    /// Longitude of the ascending node, degrees.
    pub node_deg: f64,
    /// Argument of perihelion, degrees.
    pub peri_deg: f64,
    /// Julian date of a perihelion passage.
    pub tp_jd: f64,
}

impl Elements {
    /// Validated constructor: `None` unless the orbit is a bound, finite ellipse (so a malformed online record can
    /// never reach the solver).
    #[must_use]
    pub fn new(
        a_au: f64,
        e: f64,
        incl_deg: f64,
        node_deg: f64,
        peri_deg: f64,
        tp_jd: f64,
    ) -> Option<Self> {
        let ok = [a_au, e, incl_deg, node_deg, peri_deg, tp_jd]
            .iter()
            .all(|v| v.is_finite())
            && (0.01..=100_000.0).contains(&a_au)
            && (0.0..0.999_9).contains(&e)
            && (0.0..=180.0).contains(&incl_deg)
            && (1.0e5..=5.0e6).contains(&tp_jd);
        ok.then_some(Self {
            a_au,
            e,
            incl_deg,
            node_deg,
            peri_deg,
            tp_jd,
        })
    }

    /// Orbital period in days (Kepler's third law around the Sun).
    #[must_use]
    pub fn period_days(&self) -> f64 {
        365.256_363 * self.a_au.powf(1.5)
    }

    /// Heliocentric ecliptic position in AU at a Julian date.
    #[must_use]
    pub fn position_au(&self, jd: f64) -> DVec3 {
        let m = (std::f64::consts::TAU * (jd - self.tp_jd) / self.period_days())
            .rem_euclid(std::f64::consts::TAU);
        let e_anom = solve_kepler(m, self.e);
        let (se, ce) = e_anom.sin_cos();
        let x = self.a_au * (ce - self.e);
        let y = self.a_au * (1.0 - self.e * self.e).sqrt() * se;
        let (sw, cw) = self.peri_deg.to_radians().sin_cos();
        let (si, ci) = self.incl_deg.to_radians().sin_cos();
        let (sn, cn) = self.node_deg.to_radians().sin_cos();
        let (x1, y1) = (x * cw - y * sw, x * sw + y * cw);
        DVec3::new(x1 * cn - y1 * ci * sn, x1 * sn + y1 * ci * cn, y1 * si)
    }
}

/// Solves `E − e·sin E = M` by Newton iteration (always converges for `e < 0.9999` from `E₀ = π` when `e > 0.8`).
#[must_use]
pub fn solve_kepler(m: f64, e: f64) -> f64 {
    let mut ea = if e > 0.8 { std::f64::consts::PI } else { m };
    for _ in 0..50 {
        let d = (ea - e * ea.sin() - m) / (1.0 - e * ea.cos());
        ea -= d;
        if d.abs() < 1e-12 {
            break;
        }
    }
    ea
}

/// Geocentric Moon: `(ecliptic longitude°, latitude°, distance km)` of date, from Meeus ch. 47 (main terms).
#[must_use]
pub fn moon_geocentric(jde: f64) -> (f64, f64, f64) {
    let t = (jde - JD_J2000) / 36_525.0;
    let d_ =
        |a: f64, b: f64, c: f64, t: f64| (a + b * t + c * t * t).rem_euclid(360.0).to_radians();
    let lp = (218.316_447_7 + 481_267.881_234_21 * t - 0.001_578_6 * t * t).rem_euclid(360.0);
    let d = d_(297.850_192_1, 445_267.111_403_4, -0.001_881_9, t);
    let m = d_(357.529_109_2, 35_999.050_290_9, -0.000_153_6, t);
    let mp = d_(134.963_396_4, 477_198.867_505_5, 0.008_741_4, t);
    let f = d_(93.272_095_0, 483_202.017_523_3, -0.003_653_9, t);
    let ecc = 1.0 - 0.002_516 * t - 0.000_007_4 * t * t;
    let ef = |m_mult: i32| match m_mult.abs() {
        1 => ecc,
        2 => ecc * ecc,
        _ => 1.0,
    };
    // (D, M, M', F, Σl [1e-6 °], Σr [1e-3 km])
    const LR: [(i8, i8, i8, i8, f64, f64); 28] = [
        (0, 0, 1, 0, 6_288_774.0, -20_905_355.0),
        (2, 0, -1, 0, 1_274_027.0, -3_699_111.0),
        (2, 0, 0, 0, 658_314.0, -2_955_968.0),
        (0, 0, 2, 0, 213_618.0, -569_925.0),
        (0, 1, 0, 0, -185_116.0, 48_888.0),
        (0, 0, 0, 2, -114_332.0, -3_149.0),
        (2, 0, -2, 0, 58_793.0, 246_158.0),
        (2, -1, -1, 0, 57_066.0, -152_138.0),
        (2, 0, 1, 0, 53_322.0, -170_733.0),
        (2, -1, 0, 0, 45_758.0, -204_586.0),
        (0, 1, -1, 0, -40_923.0, -129_620.0),
        (1, 0, 0, 0, -34_720.0, 108_743.0),
        (0, 1, 1, 0, -30_383.0, 104_755.0),
        (2, 0, 0, -2, 15_327.0, 10_321.0),
        (0, 0, 1, 2, -12_528.0, 0.0),
        (0, 0, 1, -2, 10_980.0, 79_661.0),
        (4, 0, -1, 0, 10_675.0, -34_782.0),
        (0, 0, 3, 0, 10_034.0, -23_210.0),
        (4, 0, -2, 0, 8_548.0, -21_636.0),
        (2, 1, -1, 0, -7_888.0, 24_208.0),
        (2, 1, 0, 0, -6_766.0, 30_824.0),
        (1, 0, -1, 0, -5_163.0, -8_379.0),
        (1, 1, 0, 0, 4_987.0, -16_675.0),
        (2, -1, 1, 0, 4_036.0, -12_831.0),
        (2, 0, 2, 0, 3_994.0, -10_445.0),
        (4, 0, 0, 0, 3_861.0, -11_650.0),
        (2, 0, -3, 0, 3_665.0, 14_403.0),
        (0, 1, -2, 0, -2_689.0, -7_003.0),
    ];
    // (D, M, M', F, Σb [1e-6 °])
    const B: [(i8, i8, i8, i8, f64); 30] = [
        (0, 0, 0, 1, 5_128_122.0),
        (0, 0, 1, 1, 280_602.0),
        (0, 0, 1, -1, 277_693.0),
        (2, 0, 0, -1, 173_237.0),
        (2, 0, -1, 1, 55_413.0),
        (2, 0, -1, -1, 46_271.0),
        (2, 0, 0, 1, 32_573.0),
        (0, 0, 2, 1, 17_198.0),
        (2, 0, 1, -1, 9_266.0),
        (0, 0, 2, -1, 8_822.0),
        (2, -1, 0, -1, 8_216.0),
        (2, 0, -2, -1, 4_324.0),
        (2, 0, 1, 1, 4_200.0),
        (2, 1, 0, -1, -3_359.0),
        (2, -1, -1, 1, 2_463.0),
        (2, -1, 0, 1, 2_211.0),
        (2, -1, -1, -1, 2_065.0),
        (0, 1, -1, -1, -1_870.0),
        (4, 0, -1, -1, 1_828.0),
        (0, 1, 0, 1, -1_794.0),
        (0, 0, 0, 3, -1_749.0),
        (0, 1, -1, 1, -1_565.0),
        (1, 0, 0, 1, -1_491.0),
        (0, 1, 1, 1, -1_475.0),
        (0, 1, 1, -1, -1_410.0),
        (0, 1, 0, -1, -1_344.0),
        (1, 0, 0, -1, -1_335.0),
        (0, 0, 3, 1, 1_107.0),
        (4, 0, 0, -1, 1_021.0),
        (4, 0, -1, 1, 833.0),
    ];
    let arg = |dm: i8, mm: i8, mpm: i8, fm: i8| {
        f64::from(dm) * d + f64::from(mm) * m + f64::from(mpm) * mp + f64::from(fm) * f
    };
    let (mut sl, mut sr) = (0.0, 0.0);
    for &(dm, mm, mpm, fm, l, r) in &LR {
        let a = arg(dm, mm, mpm, fm);
        let e = ef(i32::from(mm));
        sl += l * e * a.sin();
        sr += r * e * a.cos();
    }
    let mut sb = 0.0;
    for &(dm, mm, mpm, fm, b) in &B {
        sb += b * ef(i32::from(mm)) * arg(dm, mm, mpm, fm).sin();
    }
    (
        (lp + sl / 1.0e6).rem_euclid(360.0),
        sb / 1.0e6,
        385_000.56 + sr / 1.0e3,
    )
}

/// How a body moves.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Motion {
    /// The origin of the world frame.
    Origin,
    /// VSOP87 planet.
    Planet(Planet),
    /// The Moon (Meeus).
    Moon,
    /// Circular orbit about the parent in the ecliptic plane (schematic phase).
    Circular {
        /// Orbital radius, km.
        a_km: f64,
        /// Period, days (negative = retrograde).
        period_days: f64,
        /// Phase at J2000, degrees (schematic).
        phase_deg: f64,
    },
    /// Heliocentric Kepler orbit.
    Kepler(Elements),
}

/// A static description of one body.
#[derive(Debug, Clone, PartialEq)]
pub struct BodyDef {
    /// Display name.
    pub name: String,
    /// Class.
    pub kind: BodyKind,
    /// Index of the parent body (moons), else `None`.
    pub parent: Option<usize>,
    /// Mean radius, km.
    pub radius_km: f64,
    /// Display colour.
    pub color: [u8; 3],
    /// Motion model.
    pub motion: Motion,
    /// Data quality.
    pub provenance: Provenance,
}

const SAMPLES: usize = 160;

/// Most online small bodies that are ever added (bounds memory and label clutter).
pub const MAX_ONLINE_BODIES: usize = 64;

/// A small body fetched from an online source. Already validated: the elements come from [`Elements::new`].
#[derive(Debug, Clone, PartialEq)]
pub struct OnlineBody {
    /// Display name (sanitised again on use).
    pub name: String,
    /// Validated heliocentric elements.
    pub elements: Elements,
}

/// The body table and precomputed orbit paths.
#[derive(Debug, Clone)]
pub struct SolarSystem {
    bodies: Vec<BodyDef>,
    /// Closed orbit polylines relative to each body's parent (or the Sun), parsecs; empty for the Sun.
    orbits: Vec<Vec<DVec3>>,
    /// Number of built-in bodies (online ones follow).
    builtin_len: usize,
}

fn body(
    name: &str,
    kind: BodyKind,
    parent: Option<usize>,
    radius_km: f64,
    color: [u8; 3],
    motion: Motion,
    provenance: Provenance,
) -> BodyDef {
    BodyDef {
        name: name.to_owned(),
        kind,
        parent,
        radius_km,
        color,
        motion,
        provenance,
    }
}

fn kepler(a: f64, e: f64, i: f64, node: f64, peri: f64, tp: f64) -> Motion {
    // The constants below are fixed and valid; an invalid one would fall back to a circle of the same size.
    Motion::Kepler(Elements::new(a, e, i, node, peri, tp).unwrap_or(Elements {
        a_au: a.clamp(0.01, 1.0e5),
        e: 0.0,
        incl_deg: 0.0,
        node_deg: 0.0,
        peri_deg: 0.0,
        tp_jd: JD_J2000,
    }))
}

impl SolarSystem {
    /// Builds the built-in system (Sun, planets, Moon, major moons, dwarf planets, Sedna, Halley).
    #[must_use]
    pub fn new() -> Self {
        use BodyKind::{DwarfPlanet, Moon, Planet as P, SmallBody, Star};
        use Provenance::{Approximate, Computed, Schematic};
        let mut b = vec![body(
            "Sun",
            Star,
            None,
            695_700.0,
            [255, 236, 190],
            Motion::Origin,
            Computed,
        )];
        let planets = [
            ("Mercury", Planet::Mercury, 2_439.7, [175, 165, 155]),
            ("Venus", Planet::Venus, 6_051.8, [235, 205, 145]),
            ("Earth", Planet::Earth, 6_371.0, [90, 150, 255]),
            ("Mars", Planet::Mars, 3_389.5, [225, 110, 70]),
            ("Jupiter", Planet::Jupiter, 69_911.0, [225, 185, 145]),
            ("Saturn", Planet::Saturn, 58_232.0, [235, 210, 155]),
            ("Uranus", Planet::Uranus, 25_362.0, [150, 225, 230]),
            ("Neptune", Planet::Neptune, 24_622.0, [90, 120, 240]),
        ];
        let mut idx = std::collections::HashMap::new();
        for (name, p, r, c) in planets {
            idx.insert(name, b.len());
            b.push(body(name, P, None, r, c, Motion::Planet(p), Computed));
        }
        let moon_of = |b: &mut Vec<BodyDef>,
                       parent: &str,
                       name: &str,
                       a_km: f64,
                       days: f64,
                       r: f64,
                       ph: f64| {
            let p = idx.get(parent).copied();
            b.push(body(
                name,
                Moon,
                p,
                r,
                [200, 200, 205],
                Motion::Circular {
                    a_km,
                    period_days: days,
                    phase_deg: ph,
                },
                Schematic,
            ));
        };
        // The Moon itself is computed, not schematic.
        let earth = idx.get("Earth").copied();
        b.push(body(
            "Moon",
            Moon,
            earth,
            1_737.4,
            [215, 215, 210],
            Motion::Moon,
            Computed,
        ));
        for (parent, name, a, p, r, ph) in [
            ("Mars", "Phobos", 9_376.0, 0.3189, 11.1, 0.0),
            ("Mars", "Deimos", 23_463.0, 1.2624, 6.2, 90.0),
            ("Jupiter", "Io", 421_800.0, 1.769_138, 1_821.6, 0.0),
            ("Jupiter", "Europa", 671_100.0, 3.551_181, 1_560.8, 120.0),
            (
                "Jupiter",
                "Ganymede",
                1_070_400.0,
                7.154_553,
                2_634.1,
                240.0,
            ),
            (
                "Jupiter",
                "Callisto",
                1_882_700.0,
                16.689_018,
                2_410.3,
                60.0,
            ),
            ("Saturn", "Mimas", 185_540.0, 0.9424, 198.2, 0.0),
            ("Saturn", "Enceladus", 238_040.0, 1.3702, 252.1, 70.0),
            ("Saturn", "Tethys", 294_670.0, 1.8878, 531.1, 140.0),
            ("Saturn", "Dione", 377_420.0, 2.7369, 561.4, 210.0),
            ("Saturn", "Rhea", 527_070.0, 4.5175, 763.8, 280.0),
            ("Saturn", "Titan", 1_221_870.0, 15.9454, 2_574.7, 30.0),
            ("Saturn", "Iapetus", 3_560_840.0, 79.3215, 734.5, 100.0),
            ("Uranus", "Miranda", 129_900.0, 1.4135, 235.8, 0.0),
            ("Uranus", "Ariel", 190_900.0, 2.5204, 578.9, 90.0),
            ("Uranus", "Umbriel", 266_000.0, 4.1442, 584.7, 180.0),
            ("Uranus", "Titania", 436_300.0, 8.7059, 788.9, 270.0),
            ("Uranus", "Oberon", 583_500.0, 13.4632, 761.4, 45.0),
            ("Neptune", "Triton", 354_760.0, -5.8769, 1_353.4, 0.0),
        ] {
            moon_of(&mut b, parent, name, a, p, r, ph);
        }
        // Dwarf planets and small bodies: approximate hand-entered elements (see module docs).
        let pluto = b.len();
        b.push(body(
            "Pluto",
            DwarfPlanet,
            None,
            1_188.3,
            [205, 185, 165],
            kepler(39.482, 0.2488, 17.14, 110.299, 113.834, 2_447_774.5),
            Approximate,
        ));
        b.push(body(
            "Charon",
            Moon,
            Some(pluto),
            606.0,
            [175, 170, 170],
            Motion::Circular {
                a_km: 19_591.0,
                period_days: 6.3872,
                phase_deg: 0.0,
            },
            Schematic,
        ));
        for (name, r, c, m) in [
            (
                "Ceres",
                469.7,
                [190, 185, 180],
                kepler(2.7675, 0.0758, 10.594, 80.30, 73.60, 2_458_222.5),
            ),
            (
                "Eris",
                1_163.0,
                [225, 225, 230],
                kepler(67.78, 0.4407, 44.04, 35.95, 151.64, 2_341_000.0),
            ),
            (
                "Haumea",
                780.0,
                [220, 215, 225],
                kepler(43.13, 0.1949, 28.21, 122.17, 239.0, 2_448_500.0),
            ),
            (
                "Makemake",
                715.0,
                [215, 160, 130],
                kepler(45.79, 0.159, 28.98, 79.38, 294.8, 2_406_500.0),
            ),
        ] {
            b.push(body(name, DwarfPlanet, None, r, c, m, Approximate));
        }
        b.push(body(
            "Sedna",
            SmallBody,
            None,
            500.0,
            [200, 90, 70],
            kepler(506.0, 0.8496, 11.93, 144.5, 311.4, 2_479_487.0),
            Approximate,
        ));
        b.push(body(
            "Halley's Comet",
            SmallBody,
            None,
            5.5,
            [190, 225, 255],
            kepler(17.834, 0.967_14, 162.26, 58.42, 111.33, 2_446_470.5),
            Approximate,
        ));
        let mut sys = Self {
            builtin_len: b.len(),
            bodies: b,
            orbits: Vec::new(),
        };
        sys.orbits = (0..sys.bodies.len()).map(|i| sys.sample_orbit(i)).collect();
        sys
    }

    /// All bodies, index-stable.
    #[must_use]
    pub fn bodies(&self) -> &[BodyDef] {
        &self.bodies
    }

    /// Replaces the online small bodies (everything after the built-in table) with `online`: names are sanitised
    /// (control characters dropped, ≤ 40 chars), duplicates of existing names are skipped, at most
    /// [`MAX_ONLINE_BODIES`] are kept. Returns how many were added.
    pub fn set_online_bodies(&mut self, online: &[OnlineBody]) -> usize {
        self.bodies.truncate(self.builtin_len);
        self.orbits.truncate(self.builtin_len);
        for ob in online {
            if self.bodies.len() - self.builtin_len >= MAX_ONLINE_BODIES {
                break;
            }
            let name: String = ob
                .name
                .chars()
                .filter(|c| !c.is_control())
                .take(40)
                .collect::<String>()
                .trim()
                .to_owned();
            if name.is_empty()
                || self
                    .bodies
                    .iter()
                    .any(|b| b.name.eq_ignore_ascii_case(&name))
            {
                continue;
            }
            self.bodies.push(body(
                &name,
                BodyKind::SmallBody,
                None,
                5.0,
                [190, 220, 255],
                Motion::Kepler(ob.elements),
                Provenance::Online,
            ));
            let i = self.bodies.len() - 1;
            let path = self.sample_orbit(i);
            self.orbits.push(path);
        }
        self.bodies.len() - self.builtin_len
    }

    /// Index of a body by exact name.
    #[must_use]
    pub fn index_of(&self, name: &str) -> Option<usize> {
        self.bodies.iter().position(|b| b.name == name)
    }

    /// Orbit polyline of body `i` relative to its parent (parsecs); empty for the Sun.
    #[must_use]
    pub fn orbit(&self, i: usize) -> &[DVec3] {
        self.orbits.get(i).map_or(&[], Vec::as_slice)
    }

    /// Position of a body relative to its parent (or the Sun), parsecs, world frame.
    fn relative_pc(&self, i: usize, jd: f64) -> DVec3 {
        let Some(def) = self.bodies.get(i) else {
            return DVec3::ZERO;
        };
        match def.motion {
            Motion::Origin => DVec3::ZERO,
            Motion::Planet(p) => ecliptic_to_equatorial(p.ecliptic_au(jd)) * AU_PC,
            Motion::Kepler(el) => ecliptic_to_equatorial(el.position_au(jd)) * AU_PC,
            Motion::Moon => {
                let (lon, lat, km) = moon_geocentric(jd);
                let t = (jd - JD_J2000) / 36_525.0;
                let lon = (lon - 1.396_971_3 * t).to_radians(); // precess back to the J2000 ecliptic
                let lat = lat.to_radians();
                let v = DVec3::new(lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin());
                ecliptic_to_equatorial(v) * (km / KM_PER_AU * AU_PC)
            }
            Motion::Circular {
                a_km,
                period_days,
                phase_deg,
            } => {
                let th = (phase_deg + 360.0 * (jd - JD_J2000) / period_days).to_radians();
                ecliptic_to_equatorial(DVec3::new(th.cos(), th.sin(), 0.0))
                    * (a_km / KM_PER_AU * AU_PC)
            }
        }
    }

    /// Heliocentric positions of every body at `jd`, parsecs (same order as [`Self::bodies`]).
    #[must_use]
    pub fn positions(&self, jd: f64) -> Vec<DVec3> {
        let mut out = vec![DVec3::ZERO; self.bodies.len()];
        // Parents precede their children in the table, so one forward pass suffices.
        for i in 0..self.bodies.len() {
            let rel = self.relative_pc(i, jd);
            out[i] = match self.bodies[i].parent {
                Some(p) if p < i => out[p] + rel,
                _ => rel,
            };
        }
        out
    }

    fn sample_orbit(&self, i: usize) -> Vec<DVec3> {
        let Some(def) = self.bodies.get(i) else {
            return Vec::new();
        };
        let (period, start) = match def.motion {
            Motion::Origin => return Vec::new(),
            Motion::Planet(p) => (p.period_days(), JD_J2000),
            Motion::Kepler(el) => (el.period_days(), el.tp_jd),
            Motion::Moon => (27.321_66, JD_J2000),
            Motion::Circular { period_days, .. } => (period_days.abs(), JD_J2000),
        };
        (0..=SAMPLES)
            .map(|k| self.relative_pc(i, start + period * k as f64 / SAMPLES as f64))
            .collect()
    }
}

impl Default for SolarSystem {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moon_matches_meeus_worked_example() {
        // Meeus, Astronomical Algorithms, example 47.a: 1992 April 12, 0h TD (JDE 2448724.5):
        // λ = 133.167265° (mean of date, no nutation), β = −3.229126°, Δ = 368 409.7 km.
        let (lon, lat, km) = moon_geocentric(2_448_724.5);
        assert!((lon - 133.167).abs() < 0.08, "lon {lon}");
        assert!((lat + 3.229).abs() < 0.05, "lat {lat}");
        assert!((km - 368_409.7).abs() < 800.0, "dist {km}");
    }

    #[test]
    fn moon_distance_stays_within_its_real_range_over_two_years() {
        for k in 0..740 {
            let (_, _, km) = moon_geocentric(JD_J2000 + f64::from(k));
            assert!((354_000.0..408_500.0).contains(&km), "{km} at day {k}");
        }
    }

    #[test]
    fn kepler_solver_satisfies_its_equation_even_for_comets() {
        for e in [0.0, 0.3, 0.9, 0.967_14, 0.999] {
            for k in 0..64 {
                let m = f64::from(k) * 0.1;
                let ea = solve_kepler(m, e);
                assert!((ea - e * ea.sin() - m).abs() < 1e-9, "e={e} m={m}");
            }
        }
    }

    #[test]
    fn earth_is_one_au_out_and_moves_through_the_year() {
        let sys = SolarSystem::new();
        let earth = sys.index_of("Earth").unwrap_or(0);
        let mut min = f64::MAX;
        let mut max = 0.0f64;
        for d in 0..366 {
            let p = sys.positions(JD_J2000 + f64::from(d))[earth];
            let au = p.length() / AU_PC;
            min = min.min(au);
            max = max.max(au);
        }
        assert!(
            min > 0.982 && max < 1.018,
            "perihelion/aphelion {min} {max}"
        );
        // Heliocentric longitude of Earth at J2000.0 is about 100.4° (the Sun appears at 280.4°).
        let p = sys.positions(JD_J2000)[earth];
        let lon = (p.y.atan2(p.x).to_degrees() + 360.0) % 360.0;
        assert!(lon > 90.0 && lon < 110.0, "{lon}");
    }

    #[test]
    fn planet_distances_are_in_their_real_ranges() {
        let sys = SolarSystem::new();
        let jd = 2_460_000.0;
        let pos = sys.positions(jd);
        for (name, lo, hi) in [
            ("Mercury", 0.30, 0.47),
            ("Venus", 0.71, 0.73),
            ("Mars", 1.38, 1.67),
            ("Jupiter", 4.95, 5.46),
            ("Saturn", 9.0, 10.1),
            ("Uranus", 18.2, 20.1),
            ("Neptune", 29.8, 30.4),
        ] {
            let i = sys.index_of(name).unwrap_or(0);
            let au = pos[i].length() / AU_PC;
            assert!((lo..hi).contains(&au), "{name} at {au} AU");
        }
    }

    #[test]
    fn moons_stay_with_their_parents() {
        let sys = SolarSystem::new();
        let pos = sys.positions(2_460_100.0);
        for (i, def) in sys.bodies().iter().enumerate() {
            if let Some(p) = def.parent {
                assert!(p < i, "parents precede children");
                let d_km = (pos[i] - pos[p]).length() / AU_PC * KM_PER_AU;
                assert!(d_km > 5_000.0 && d_km < 4.0e6, "{} at {d_km} km", def.name);
            }
        }
        let moon = sys.index_of("Moon").unwrap_or(0);
        let earth = sys.index_of("Earth").unwrap_or(0);
        let d = (pos[moon] - pos[earth]).length() / AU_PC * KM_PER_AU;
        assert!((350_000.0..410_000.0).contains(&d), "{d}");
    }

    #[test]
    fn orbit_paths_close_and_scale_with_the_orbit() {
        let sys = SolarSystem::new();
        assert!(sys.orbit(0).is_empty(), "the Sun has no orbit");
        for i in 1..sys.bodies().len() {
            let o = sys.orbit(i);
            assert_eq!(o.len(), SAMPLES + 1, "{}", sys.bodies()[i].name);
            let gap = (o[0] - o[SAMPLES]).length();
            let size = o.iter().map(|p| p.length()).fold(0.0, f64::max);
            assert!(
                gap < size * 0.02,
                "{} does not close: {gap} vs {size}",
                sys.bodies()[i].name
            );
        }
    }

    #[test]
    fn halley_is_near_perihelion_in_1986_and_far_out_now() {
        let sys = SolarSystem::new();
        let h = sys.index_of("Halley's Comet").unwrap_or(0);
        let peri = sys.positions(2_446_470.5)[h].length() / AU_PC;
        assert!((peri - 0.586).abs() < 0.02, "perihelion distance {peri}");
        let now = sys.positions(2_461_000.0)[h].length() / AU_PC;
        assert!(now > 30.0, "{now}");
    }

    #[test]
    fn invalid_elements_are_refused() {
        assert!(Elements::new(1.0, 0.1, 5.0, 0.0, 0.0, 2.4e6).is_some());
        for bad in [
            Elements::new(f64::NAN, 0.1, 5.0, 0.0, 0.0, 2.4e6),
            Elements::new(1.0, 1.0, 5.0, 0.0, 0.0, 2.4e6),
            Elements::new(1.0, -0.1, 5.0, 0.0, 0.0, 2.4e6),
            Elements::new(-3.0, 0.1, 5.0, 0.0, 0.0, 2.4e6),
            Elements::new(1.0, 0.1, 200.0, 0.0, 0.0, 2.4e6),
            Elements::new(1.0, 0.1, 5.0, 0.0, 0.0, f64::INFINITY),
        ] {
            assert!(bad.is_none());
        }
    }

    #[test]
    fn non_finite_time_does_not_panic() {
        let sys = SolarSystem::new();
        let _ = sys.positions(f64::NAN);
        let _ = sys.positions(f64::INFINITY);
    }
}

#[cfg(test)]
mod online_tests {
    use super::*;

    fn ob(name: &str, a: f64) -> OnlineBody {
        OnlineBody {
            name: name.to_owned(),
            elements: Elements::new(a, 0.5, 10.0, 20.0, 30.0, 2_460_000.0).unwrap(),
        }
    }

    #[test]
    fn online_bodies_replace_each_time_and_are_bounded_and_sanitised() {
        let mut s = SolarSystem::new();
        let base = s.bodies().len();
        let many: Vec<_> = (0..200).map(|i| ob(&format!("X{i}"), 3.0)).collect();
        assert_eq!(s.set_online_bodies(&many), MAX_ONLINE_BODIES);
        assert_eq!(s.bodies().len(), base + MAX_ONLINE_BODIES);
        assert_eq!(s.set_online_bodies(&[ob("Comet\u{7}\n Z", 4.0)]), 1);
        assert_eq!(s.bodies().len(), base + 1);
        let b = &s.bodies()[base];
        assert!(!b.name.chars().any(char::is_control));
        assert_eq!(b.provenance, Provenance::Online);
        assert!(!s.orbit(base).is_empty());
        // Duplicates of built-ins and empty names are skipped.
        assert_eq!(
            s.set_online_bodies(&[ob("halley's COMET", 3.0), ob("  ", 3.0)]),
            0
        );
        // Positions stay finite.
        assert!(s.positions(2_461_000.0).iter().all(|p| p.is_finite()));
    }
}
