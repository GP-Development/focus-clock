//! Point clouds the GPU draws, and the generators for the procedural / curated layers.
//!
//! Every cloud carries its own **unit** (parsecs per coordinate unit) and **origin** (world-frame parsecs), so vertices
//! stay small `f32` numbers relative to something near them whatever the scale (AU for belts, pc for stars, kpc for
//! the galaxy, Mpc for the cosmic web). Generators are deterministic (fixed seed, own tiny PRNG — no `rand`).
//!
//! **Honesty rule (ADR-0013):** [`Provenance`](crate::solar::Provenance) says which data is a real catalogue entry,
//! which is approximate and which is generated. The Milky Way point cloud and the cosmic web are `Procedural`:
//! statistically plausible, *not* real individual stars or galaxies.

use glam::DVec3;

use crate::coords::{
    AU_PC, SUN_GC_PC, bv_to_rgb, ecliptic_to_equatorial, galactic_centre_dir,
    galactic_to_equatorial, radec_to_vec,
};
use crate::data::Catalog;
use crate::solar::Provenance;

/// How the shader turns a vertex into a sprite.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PointMode {
    /// Point source whose `param` is absolute magnitude; brightness follows the distance to the camera.
    Star,
    /// Soft additive sprite whose `param` is a world radius in the cloud's own units.
    Glow,
}

/// One vertex.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    /// Position in the cloud's units, relative to the cloud origin.
    pub pos: [f32; 3],
    /// Straight RGBA (the alpha is the sprite's peak intensity).
    pub rgba: [u8; 4],
    /// Absolute magnitude (`Star`) or radius (`Glow`).
    pub param: f32,
}

/// The clouds, in draw order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum LayerId {
    /// Asteroid belt, Kuiper belt and Oort cloud (units: AU).
    Belts,
    /// Catalogue stars (units: pc).
    Stars,
    /// Procedural Milky Way (units: kpc).
    MilkyWay,
    /// Curated Local Group galaxies (units: kpc).
    LocalGroup,
    /// Curated clusters + procedural cosmic web (units: Mpc).
    Web,
}

impl LayerId {
    /// All layers in draw order.
    pub const ALL: [Self; 5] = [
        Self::Belts,
        Self::Stars,
        Self::MilkyWay,
        Self::LocalGroup,
        Self::Web,
    ];

    /// Stable small integer (GPU buffer key).
    #[must_use]
    pub fn index(self) -> u32 {
        Self::ALL.iter().position(|l| *l == self).unwrap_or(0) as u32
    }
}

/// A set of points sharing a unit and origin.
#[derive(Debug, Clone, PartialEq)]
pub struct PointCloud {
    /// Which layer this is.
    pub id: LayerId,
    /// Parsecs per coordinate unit.
    pub unit_pc: f64,
    /// World-frame position of the cloud's origin, parsecs.
    pub origin_pc: DVec3,
    /// Sprite model.
    pub mode: PointMode,
    /// Where the data comes from.
    pub provenance: Provenance,
    /// Vertices.
    pub points: Vec<Point>,
}

/// xorshift64* — deterministic, tiny, and not for anything security-related.
#[derive(Debug, Clone)]
pub struct Rng(u64);

impl Rng {
    /// Seeded generator (a zero seed is remapped; the sequence is fixed for a given seed).
    #[must_use]
    pub fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }
    /// Next 64 random bits.
    pub fn next_u64(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }
    /// Uniform in `[0, 1)`.
    pub fn unit(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 / (1u64 << 53) as f64
    }
    /// Uniform in `[lo, hi)`.
    pub fn range(&mut self, lo: f64, hi: f64) -> f64 {
        lo + (hi - lo) * self.unit()
    }
    /// Standard normal (Box–Muller).
    pub fn gauss(&mut self) -> f64 {
        let u1 = self.unit().max(1e-12);
        let u2 = self.unit();
        (-2.0 * u1.ln()).sqrt() * (std::f64::consts::TAU * u2).cos()
    }
    /// Uniformly random unit vector.
    pub fn direction(&mut self) -> DVec3 {
        let z = self.range(-1.0, 1.0);
        let a = self.range(0.0, std::f64::consts::TAU);
        let r = (1.0 - z * z).sqrt();
        DVec3::new(r * a.cos(), r * a.sin(), z)
    }
}

fn pt(p: DVec3, rgb: [u8; 3], alpha: f64, param: f64) -> Point {
    Point {
        pos: [p.x as f32, p.y as f32, p.z as f32],
        rgba: [rgb[0], rgb[1], rgb[2], alpha.clamp(0.0, 255.0) as u8],
        param: param as f32,
    }
}

/// Distance assumed for catalogue stars with no parallax (drawn on a sphere; flagged in the info card).
pub const UNKNOWN_DISTANCE_PC: f64 = 400.0;

/// World position of a catalogue star, parsecs.
#[must_use]
pub fn star_world_pos(s: &crate::data::Star) -> DVec3 {
    let d = if s.has_distance() {
        f64::from(s.dist_pc)
    } else {
        UNKNOWN_DISTANCE_PC
    };
    radec_to_vec(f64::from(s.ra_deg), f64::from(s.dec_deg)) * d
}

/// Absolute magnitude of a catalogue star (using the assumed distance when the catalogue has none).
#[must_use]
pub fn star_abs_mag(s: &crate::data::Star) -> f64 {
    let d = if s.has_distance() {
        f64::from(s.dist_pc)
    } else {
        UNKNOWN_DISTANCE_PC
    };
    f64::from(s.mag) - 5.0 * (d / 10.0).log10()
}

/// The catalogue-star cloud (units: pc, origin: the Sun).
#[must_use]
pub fn star_cloud(catalog: &Catalog) -> PointCloud {
    let points = catalog
        .stars
        .iter()
        .map(|s| pt(star_world_pos(s), bv_to_rgb(s.bv), 255.0, star_abs_mag(s)))
        .collect();
    PointCloud {
        id: LayerId::Stars,
        unit_pc: 1.0,
        origin_pc: DVec3::ZERO,
        mode: PointMode::Star,
        provenance: Provenance::Catalogue,
        points,
    }
}

/// Asteroid belt, Kuiper belt and Oort cloud (units: AU, origin: the Sun). **Procedural** — a density model, not
/// individual objects.
#[must_use]
pub fn belt_cloud(seed: u64) -> PointCloud {
    let mut rng = Rng::new(seed);
    let mut points = Vec::new();
    let mut add = |p: DVec3, rgb: [u8; 3], a: f64, r: f64| {
        points.push(pt(ecliptic_to_equatorial(p), rgb, a, r));
    };
    for _ in 0..9_000 {
        // Main belt 2.1–3.3 AU, thin and slightly inclined.
        let r = rng.range(2.1, 3.3);
        let th = rng.range(0.0, std::f64::consts::TAU);
        add(
            DVec3::new(r * th.cos(), r * th.sin(), rng.gauss() * 0.18),
            [170, 160, 150],
            14.0,
            0.05,
        );
    }
    for _ in 0..9_000 {
        // Kuiper belt 30–50 AU, thicker.
        let r = rng.range(30.0, 50.0);
        let th = rng.range(0.0, std::f64::consts::TAU);
        add(
            DVec3::new(r * th.cos(), r * th.sin(), rng.gauss() * 4.0),
            [130, 160, 200],
            12.0,
            0.5,
        );
    }
    for _ in 0..7_000 {
        // Oort cloud: log-uniform shell 2 000–100 000 AU.
        let r = 10f64.powf(rng.range(2_000f64.log10(), 100_000f64.log10()));
        add(rng.direction() * r, [120, 150, 190], 9.0, r * 0.25);
    }
    PointCloud {
        id: LayerId::Belts,
        unit_pc: AU_PC,
        origin_pc: DVec3::ZERO,
        mode: PointMode::Glow,
        provenance: Provenance::Procedural,
        points,
    }
}

/// A procedural Milky Way (units: kpc, origin: the Galactic centre, which sits `8.18 kpc` from the Sun toward
/// Sagittarius). Bulge + four logarithmic spiral arms + disc + faint halo. **Procedural**: the large-scale
/// shape is schematic and no point is a real star.
#[must_use]
pub fn milky_way_cloud(seed: u64, n: usize) -> PointCloud {
    let mut rng = Rng::new(seed);
    let rot = galactic_to_equatorial();
    let tan_pitch = 12.5f64.to_radians().tan();
    let mut points = Vec::with_capacity(n);
    for _ in 0..n {
        let roll = rng.unit();
        let (p, rgb, a, r): (DVec3, [u8; 3], f64, f64) = if roll < 0.14 {
            // Bulge/bar: elongated gaussian.
            let p = DVec3::new(rng.gauss() * 1.4, rng.gauss() * 0.55, rng.gauss() * 0.45);
            (p, [255, 214, 150], 26.0, 0.12)
        } else if roll < 0.20 {
            // Faint spherical halo (old, red-yellow).
            let r = 3.0 + rng.unit().powf(1.5) * 22.0;
            (rng.direction() * r, [255, 200, 150], 7.0, 0.5)
        } else {
            // Disc: exponential radius, 70 % of the points concentrated on the spiral arms.
            let mut r = -2.6 * (1.0 - rng.unit()).max(1e-9).ln();
            r = r.clamp(0.8, 16.0);
            let arm = (rng.next_u64() % 4) as f64;
            let th = if rng.unit() < 0.7 {
                (r / 2.2).ln() / tan_pitch
                    + arm * std::f64::consts::FRAC_PI_2
                    + rng.gauss() * (0.22 + 0.02 * r)
            } else {
                rng.range(0.0, std::f64::consts::TAU)
            };
            let z = rng.gauss() * (0.18 + 0.02 * r);
            let young = rng.unit() < 0.45;
            let (rgb, a) = if young {
                ([165, 195, 255], 16.0)
            } else {
                ([255, 232, 195], 12.0)
            };
            (
                DVec3::new(r * th.cos(), r * th.sin(), z),
                rgb,
                a,
                0.2 + 0.01 * r,
            )
        };
        points.push(pt(rot * p, rgb, a, r));
    }
    PointCloud {
        id: LayerId::MilkyWay,
        unit_pc: 1_000.0,
        // GC is `SUN_GC_PC` from the Sun toward l = 0.
        origin_pc: galactic_centre_dir() * SUN_GC_PC,
        mode: PointMode::Glow,
        provenance: Provenance::Procedural,
        points,
    }
}

/// A galaxy in the curated Local Group list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Galaxy {
    /// Name.
    pub name: &'static str,
    /// Right ascension, degrees.
    pub ra_deg: f64,
    /// Declination, degrees.
    pub dec_deg: f64,
    /// Distance from the Sun, kiloparsecs (rounded literature value; ±10 %).
    pub dist_kpc: f64,
    /// Rough visual radius, kpc.
    pub radius_kpc: f64,
}

/// A galaxy cluster or supercluster centre in the curated list.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cluster {
    /// Name.
    pub name: &'static str,
    /// Right ascension, degrees.
    pub ra_deg: f64,
    /// Declination, degrees.
    pub dec_deg: f64,
    /// Distance, megaparsecs (rounded literature value).
    pub dist_mpc: f64,
    /// Rough visual radius, Mpc.
    pub radius_mpc: f64,
}

macro_rules! g {
    ($n:expr, $ra:expr, $dec:expr, $d:expr, $r:expr) => {
        Galaxy {
            name: $n,
            ra_deg: $ra,
            dec_deg: $dec,
            dist_kpc: $d,
            radius_kpc: $r,
        }
    };
}
macro_rules! c {
    ($n:expr, $ra:expr, $dec:expr, $d:expr, $r:expr) => {
        Cluster {
            name: $n,
            ra_deg: $ra,
            dec_deg: $dec,
            dist_mpc: $d,
            radius_mpc: $r,
        }
    };
}

/// Members of the Local Group (hand-entered from published values; **approximate**).
pub const LOCAL_GROUP: &[Galaxy] = &[
    g!("Large Magellanic Cloud", 80.894, -69.756, 50.0, 4.5),
    g!("Small Magellanic Cloud", 13.187, -72.829, 62.0, 2.5),
    g!("Sagittarius Dwarf", 283.764, -30.545, 26.0, 2.0),
    g!("Fornax Dwarf", 39.997, -34.449, 147.0, 1.0),
    g!("Sculptor Dwarf", 15.039, -33.709, 86.0, 0.8),
    g!("Carina Dwarf", 100.403, -50.966, 105.0, 0.6),
    g!("Draco Dwarf", 260.052, 57.915, 76.0, 0.5),
    g!("Ursa Minor Dwarf", 227.285, 67.222, 76.0, 0.6),
    g!("Sextans Dwarf", 153.263, -1.613, 86.0, 0.8),
    g!("Leo I", 152.117, 12.306, 254.0, 0.4),
    g!("Leo II", 168.370, 22.152, 233.0, 0.3),
    g!("Andromeda Galaxy (M31)", 10.685, 41.269, 778.0, 30.0),
    g!("M32", 10.674, 40.865, 778.0, 1.5),
    g!("M110", 10.092, 41.685, 800.0, 3.0),
    g!("Triangulum Galaxy (M33)", 23.462, 30.660, 840.0, 9.0),
    g!("IC 10", 5.072, 59.304, 790.0, 1.5),
    g!("NGC 6822", 296.236, -14.803, 500.0, 1.5),
    g!("IC 1613", 16.199, 2.118, 740.0, 1.5),
    g!("WLM", 0.492, -15.461, 930.0, 1.2),
    g!("Leo A", 149.860, 30.747, 800.0, 0.5),
    g!("Pegasus Dwarf", 352.150, 14.740, 920.0, 1.0),
    g!("Sextans A", 152.770, -4.693, 1_430.0, 1.0),
    g!("Sextans B", 150.000, 5.333, 1_430.0, 1.0),
];

/// Notable clusters and superclusters (hand-entered; **approximate**).
pub const CLUSTERS: &[Cluster] = &[
    c!("Virgo Cluster", 186.75, 12.72, 16.5, 2.5),
    c!("Fornax Cluster", 54.62, -35.45, 19.0, 1.5),
    c!("Centaurus Cluster", 192.20, -41.31, 45.0, 2.0),
    c!("Perseus Cluster", 49.95, 41.51, 72.0, 3.0),
    c!("Great Attractor (Norma)", 243.60, -60.90, 65.0, 8.0),
    c!("Coma Cluster", 194.95, 27.98, 99.0, 3.0),
    c!("Hercules Cluster", 241.30, 17.70, 160.0, 4.0),
    c!("Shapley Concentration", 202.50, -31.50, 200.0, 15.0),
];

/// Local Group galaxies as glow sprites (units: kpc, origin: the Sun) plus the Milky Way itself.
#[must_use]
pub fn local_group_cloud() -> PointCloud {
    let mut points: Vec<Point> = LOCAL_GROUP
        .iter()
        .map(|g| {
            pt(
                radec_to_vec(g.ra_deg, g.dec_deg) * g.dist_kpc,
                [255, 238, 205],
                70.0,
                g.radius_kpc.max(0.6),
            )
        })
        .collect();
    // The Milky Way as one soft blob at the Galactic centre.
    points.push(pt(
        galactic_centre_dir() * (SUN_GC_PC / 1_000.0),
        [255, 232, 190],
        90.0,
        14.0,
    ));
    PointCloud {
        id: LayerId::LocalGroup,
        unit_pc: 1_000.0,
        origin_pc: DVec3::ZERO,
        mode: PointMode::Glow,
        provenance: Provenance::Approximate,
        points,
    }
}

/// Cosmic web (units: Mpc, origin: the Sun): the curated clusters as large blobs plus a **procedural** filament
/// network of galaxy-like points out to ~1.5 Gpc. The web is a statistical sketch, not a survey.
#[must_use]
pub fn web_cloud(seed: u64, n: usize) -> PointCloud {
    let mut rng = Rng::new(seed);
    let nodes: Vec<DVec3> = (0..420)
        .map(|_| {
            // Uniform in a ball of radius 1 500 Mpc.
            rng.direction() * (1_500.0 * rng.unit().cbrt())
        })
        .collect();
    let mut points = Vec::with_capacity(n + CLUSTERS.len() + 1);
    for _ in 0..n {
        let a = nodes[(rng.next_u64() % nodes.len() as u64) as usize];
        // Pick one of the node's few nearest neighbours as a filament partner.
        let mut best = [(f64::MAX, 0usize); 3];
        let sample = (rng.next_u64() % 40) as usize;
        for k in 0..40 {
            let j = (sample * 7 + k * 11) % nodes.len();
            let d = (nodes[j] - a).length_squared();
            if d > 1.0 && d < best[2].0 {
                best[2] = (d, j);
                best.sort_by(|x, y| x.0.total_cmp(&y.0));
            }
        }
        let partner = nodes[best[0].1.min(nodes.len() - 1)];
        let t = rng.unit();
        let on_line = a + (partner - a) * t;
        let scatter = if rng.unit() < 0.35 { 6.0 } else { 14.0 };
        let p = on_line + DVec3::new(rng.gauss(), rng.gauss(), rng.gauss()) * scatter;
        // Hubble-ish colour: warm for dense (near a node), cool otherwise.
        let warm = (1.0 - (t - 0.5).abs() * 2.0).clamp(0.0, 1.0);
        let rgb = [
            (150.0 + 90.0 * warm) as u8,
            (170.0 + 50.0 * warm) as u8,
            (255.0 - 70.0 * warm) as u8,
        ];
        points.push(pt(p, rgb, 14.0 + 12.0 * warm, 6.0));
    }
    for cl in CLUSTERS {
        points.push(pt(
            radec_to_vec(cl.ra_deg, cl.dec_deg) * cl.dist_mpc,
            [255, 225, 170],
            120.0,
            cl.radius_mpc * 1.5,
        ));
    }
    // The Local Group sits at the origin.
    points.push(pt(DVec3::ZERO, [255, 240, 210], 150.0, 1.2));
    PointCloud {
        id: LayerId::Web,
        unit_pc: 1.0e6,
        origin_pc: DVec3::ZERO,
        mode: PointMode::Glow,
        provenance: Provenance::Procedural,
        points,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rng_is_deterministic_and_in_range() {
        let (mut a, mut b) = (Rng::new(7), Rng::new(7));
        for _ in 0..100 {
            assert_eq!(a.next_u64(), b.next_u64());
        }
        let mut r = Rng::new(0);
        for _ in 0..10_000 {
            let u = r.unit();
            assert!((0.0..1.0).contains(&u));
            assert!(r.gauss().is_finite());
            assert!((r.direction().length() - 1.0).abs() < 1e-9);
        }
        assert_ne!(Rng::new(1).next_u64(), Rng::new(2).next_u64());
    }

    #[test]
    fn generated_clouds_are_finite_and_stable() {
        for cloud in [
            belt_cloud(1),
            milky_way_cloud(2, 5_000),
            web_cloud(3, 3_000),
            local_group_cloud(),
        ] {
            assert!(!cloud.points.is_empty());
            for p in &cloud.points {
                assert!(p.pos.iter().all(|v| v.is_finite()), "{:?}", cloud.id);
                assert!(p.param.is_finite() && p.param > 0.0);
            }
        }
        assert_eq!(
            milky_way_cloud(2, 100),
            milky_way_cloud(2, 100),
            "same seed ⇒ same galaxy"
        );
        assert_ne!(milky_way_cloud(2, 100), milky_way_cloud(3, 100));
    }

    #[test]
    fn procedural_clouds_are_labelled_procedural() {
        assert_eq!(belt_cloud(1).provenance, Provenance::Procedural);
        assert_eq!(milky_way_cloud(1, 10).provenance, Provenance::Procedural);
        assert_eq!(web_cloud(1, 10).provenance, Provenance::Procedural);
        assert_eq!(local_group_cloud().provenance, Provenance::Approximate);
    }

    #[test]
    fn milky_way_is_a_disc_centred_on_sagittarius_with_the_sun_8kpc_out() {
        let c = milky_way_cloud(5, 20_000);
        let origin_dist = c.origin_pc.length();
        assert!((origin_dist - SUN_GC_PC).abs() < 1.0);
        // Origin points to Sgr A* (RA ~266.4°, Dec ~ -28.9°).
        let (ra, dec) = crate::coords::vec_to_radec(c.origin_pc);
        assert!((ra - 266.4).abs() < 0.2 && (dec + 28.94).abs() < 0.2);
        // Thin: the mean |component along the galactic pole| is far smaller than the in-plane extent.
        let pole = galactic_to_equatorial().z_axis;
        let (mut z, mut r) = (0.0, 0.0);
        for p in &c.points {
            let v = DVec3::new(
                f64::from(p.pos[0]),
                f64::from(p.pos[1]),
                f64::from(p.pos[2]),
            );
            z += v.dot(pole).abs();
            r += (v - pole * v.dot(pole)).length();
        }
        assert!(z * 5.0 < r, "disc must be thin: z={z} r={r}");
    }

    #[test]
    fn catalogue_stars_keep_their_distances() {
        let cat = Catalog::embedded().expect("embedded catalogue");
        let cloud = star_cloud(&cat);
        assert_eq!(cloud.points.len(), cat.stars.len());
        let i = cat
            .star_names
            .iter()
            .find(|(_, n)| n == "Sirius")
            .map_or(0, |(i, _)| *i as usize);
        let p = cloud.points[i].pos;
        let d =
            (f64::from(p[0]).powi(2) + f64::from(p[1]).powi(2) + f64::from(p[2]).powi(2)).sqrt();
        assert!((d - 2.64).abs() < 0.1, "{d}");
        // Sirius absolute magnitude is about +1.4.
        assert!(
            (f64::from(cloud.points[i].param) - 1.42).abs() < 0.15,
            "{}",
            cloud.points[i].param
        );
        // Stars without a catalogue distance sit on the assumed sphere.
        let far = cat
            .stars
            .iter()
            .position(|s| !s.has_distance())
            .expect("some star lacks a distance");
        let p = cloud.points[far].pos;
        let d =
            (f64::from(p[0]).powi(2) + f64::from(p[1]).powi(2) + f64::from(p[2]).powi(2)).sqrt();
        assert!((d - UNKNOWN_DISTANCE_PC).abs() < 0.5, "{d}");
    }

    #[test]
    fn local_group_distances_are_physically_ordered() {
        let by = |n: &str| {
            LOCAL_GROUP
                .iter()
                .find(|g| g.name.starts_with(n))
                .map_or(0.0, |g| g.dist_kpc)
        };
        assert!(by("Large Magellanic") < by("Small Magellanic"));
        assert!(by("Small Magellanic") < by("Andromeda"));
        assert!(by("Andromeda") < by("Sextans A"));
        assert!(CLUSTERS.windows(1).all(|w| w[0].dist_mpc > 10.0));
    }
}
