//! Coordinate frames, units and sidereal time.
//!
//! **World frame:** Sun-centred (heliocentric), J2000 equatorial axes (X → vernal equinox, Z → north celestial pole),
//! unit **parsec**, double precision. Everything else (ecliptic, galactic, horizontal) is a rotation of this frame.

use glam::{DMat3, DVec3};

/// Parsecs per astronomical unit.
pub const AU_PC: f64 = 4.848_136_811_095_36e-6;
/// Kilometres per astronomical unit.
pub const KM_PER_AU: f64 = 149_597_870.7;
/// Light-years per parsec.
pub const LY_PER_PC: f64 = 3.261_563_777;
/// Kilometres per parsec.
pub const KM_PER_PC: f64 = KM_PER_AU / AU_PC;
/// Mean obliquity of the ecliptic at J2000, degrees.
pub const OBLIQUITY_J2000_DEG: f64 = 23.439_291_11;
/// Julian date of the Unix epoch.
pub const JD_UNIX_EPOCH: f64 = 2_440_587.5;
/// Julian date of J2000.0.
pub const JD_J2000: f64 = 2_451_545.0;
/// Heliocentric distance of the Sun from the Galactic centre, parsecs (≈ 8.18 kpc, GRAVITY 2019).
pub const SUN_GC_PC: f64 = 8_180.0;

/// Unix seconds → Julian date (UT; the difference to TT, about a minute, is ignored throughout).
#[must_use]
pub fn jd_from_unix(unix_s: f64) -> f64 {
    unix_s / 86_400.0 + JD_UNIX_EPOCH
}

/// Unit vector for right ascension and declination in degrees (J2000 equatorial).
#[must_use]
pub fn radec_to_vec(ra_deg: f64, dec_deg: f64) -> DVec3 {
    let (ra, dec) = (ra_deg.to_radians(), dec_deg.to_radians());
    DVec3::new(dec.cos() * ra.cos(), dec.cos() * ra.sin(), dec.sin())
}

/// Right ascension (`0..360`) and declination (degrees) of a direction. The zero vector reads as `(0, 0)`.
#[must_use]
pub fn vec_to_radec(v: DVec3) -> (f64, f64) {
    let n = v.normalize_or_zero();
    if n == DVec3::ZERO {
        return (0.0, 0.0);
    }
    (
        n.y.atan2(n.x).to_degrees().rem_euclid(360.0),
        n.z.clamp(-1.0, 1.0).asin().to_degrees(),
    )
}

/// Rotates ecliptic-J2000 coordinates to equatorial-J2000.
#[must_use]
pub fn ecliptic_to_equatorial(v: DVec3) -> DVec3 {
    let (s, c) = OBLIQUITY_J2000_DEG.to_radians().sin_cos();
    DVec3::new(v.x, v.y * c - v.z * s, v.y * s + v.z * c)
}

/// North ecliptic pole in the world frame.
#[must_use]
pub fn ecliptic_pole() -> DVec3 {
    ecliptic_to_equatorial(DVec3::Z)
}

/// Galactic axes expressed in the world frame: columns are `x` (toward the Galactic centre), `y` (rotation direction)
/// and `z` (north Galactic pole). Built from the IAU pole (RA 192.85948°, Dec 27.12825°) and Sgr A* direction.
#[must_use]
pub fn galactic_to_equatorial() -> DMat3 {
    let z = radec_to_vec(192.859_48, 27.128_25);
    let gc = radec_to_vec(266.405, -28.936_17);
    let x = (gc - z * gc.dot(z)).normalize(); // Gram–Schmidt: exactly ⟂ z
    let y = z.cross(x);
    DMat3::from_cols(x, y, z)
}

/// Direction from the Sun to the Galactic centre (world frame).
#[must_use]
pub fn galactic_centre_dir() -> DVec3 {
    galactic_to_equatorial().x_axis
}

/// Greenwich mean sidereal time in degrees (Meeus 12.4) for a Julian date.
#[must_use]
pub fn gmst_deg(jd: f64) -> f64 {
    let t = (jd - JD_J2000) / 36_525.0;
    (280.460_618_37 + 360.985_647_366_29 * (jd - JD_J2000) + 0.000_387_933 * t * t
        - t * t * t / 38_710_000.0)
        .rem_euclid(360.0)
}

/// An observer's horizon frame: converts between horizontal (azimuth from north through east, altitude) and
/// the world's equatorial directions for a latitude and local sidereal time.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Horizon {
    /// East unit vector (world frame).
    pub east: DVec3,
    /// North unit vector.
    pub north: DVec3,
    /// Zenith unit vector.
    pub up: DVec3,
}

impl Horizon {
    /// Frame for a latitude/longitude (degrees, east positive) at `jd`.
    #[must_use]
    pub fn new(lat_deg: f64, lon_deg: f64, jd: f64) -> Self {
        let lst = (gmst_deg(jd) + lon_deg).to_radians();
        let phi = lat_deg.to_radians();
        let (sl, cl) = lst.sin_cos();
        let (sp, cp) = phi.sin_cos();
        Self {
            east: DVec3::new(-sl, cl, 0.0),
            north: DVec3::new(-sp * cl, -sp * sl, cp),
            up: DVec3::new(cp * cl, cp * sl, sp),
        }
    }

    /// The degenerate "observer at the north pole" frame used when no location is set: the horizon is the celestial
    /// equator, so altitude = declination.
    #[must_use]
    pub fn celestial() -> Self {
        Self {
            east: DVec3::Y,
            north: DVec3::new(-1.0, 0.0, 0.0),
            up: DVec3::Z,
        }
    }

    /// World direction for azimuth/altitude in degrees.
    #[must_use]
    pub fn direction(&self, az_deg: f64, alt_deg: f64) -> DVec3 {
        let (az, alt) = (az_deg.to_radians(), alt_deg.to_radians());
        self.east * (alt.cos() * az.sin())
            + self.north * (alt.cos() * az.cos())
            + self.up * alt.sin()
    }

    /// Azimuth (`0..360`, from north through east) and altitude (degrees) of a world direction.
    #[must_use]
    pub fn azalt(&self, dir: DVec3) -> (f64, f64) {
        let d = dir.normalize_or_zero();
        let (e, n, u) = (d.dot(self.east), d.dot(self.north), d.dot(self.up));
        (
            e.atan2(n).to_degrees().rem_euclid(360.0),
            u.clamp(-1.0, 1.0).asin().to_degrees(),
        )
    }
}

/// Approximate blackbody colour (linear-ish sRGB, `0..=255`) for a B−V colour index (Ballesteros 2012 temperature,
/// Planckian-locus fit). Unknown index reads as a Sun-like white-yellow.
#[must_use]
pub fn bv_to_rgb(bv: Option<f32>) -> [u8; 3] {
    let bv = f64::from(bv.unwrap_or(0.65)).clamp(-0.4, 2.0);
    let t = 4600.0 * (1.0 / (0.92 * bv + 1.7) + 1.0 / (0.92 * bv + 0.62));
    let t = (t / 100.0).clamp(10.0, 400.0);
    let r = if t <= 66.0 {
        255.0
    } else {
        329.698_727_446 * (t - 60.0).powf(-0.133_204_759_2)
    };
    let g = if t <= 66.0 {
        99.470_802_586_1 * t.ln() - 161.119_568_166_1
    } else {
        288.122_169_528_3 * (t - 60.0).powf(-0.075_514_849_2)
    };
    let b = if t >= 66.0 {
        255.0
    } else if t <= 19.0 {
        0.0
    } else {
        138.517_731_223_1 * (t - 10.0).ln() - 305.044_792_730_7
    };
    [r, g, b].map(|c| c.clamp(0.0, 255.0).round() as u8)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn ecliptic_pole_is_at_the_known_equatorial_position() {
        // North ecliptic pole: RA 18h00m (270°), Dec +66.56°.
        let (ra, dec) = vec_to_radec(ecliptic_pole());
        assert!(
            close(ra, 270.0, 1e-6) && close(dec, 66.560_708_89, 1e-6),
            "{ra} {dec}"
        );
    }

    #[test]
    fn galactic_frame_is_orthonormal_and_points_at_the_known_places() {
        let m = galactic_to_equatorial();
        assert!(close(m.determinant(), 1.0, 1e-12), "right-handed rotation");
        let (ra, dec) = vec_to_radec(m.z_axis);
        assert!(close(ra, 192.859_48, 1e-6) && close(dec, 27.128_25, 1e-6));
        // l = 90°, b = 0 is at RA ≈ 318.0°, Dec ≈ +48.3° (Cygnus).
        let (ra, dec) = vec_to_radec(m.y_axis);
        assert!(
            close(ra, 318.0, 0.2) && close(dec, 48.33, 0.2),
            "{ra} {dec}"
        );
    }

    #[test]
    fn gmst_matches_meeus_example() {
        // Meeus example 12.a: 1987 April 10, 0h UT → θ0 = 13h10m46.3668s = 197.693195°.
        assert!(close(gmst_deg(2_446_895.5), 197.693_195, 1e-4));
        // J2000.0 itself: 280.46061837°.
        assert!(close(gmst_deg(JD_J2000), 280.460_618_37, 1e-8));
    }

    #[test]
    fn horizon_round_trips_and_pole_star_height_is_the_latitude() {
        let jd = jd_from_unix(1.7e9);
        let h = Horizon::new(51.5, -0.13, jd);
        for (az, alt) in [(0.0, 0.0), (90.0, 30.0), (200.0, -45.0), (359.0, 80.0)] {
            let (a2, e2) = h.azalt(h.direction(az, alt));
            assert!(close(a2, az, 1e-9) && close(e2, alt, 1e-9), "{az} {alt}");
        }
        // Celestial north pole: altitude = latitude, azimuth = north, at any time.
        let (az, alt) = h.azalt(DVec3::Z);
        assert!(close(alt, 51.5, 1e-9) && !(1e-6..=360.0 - 1e-6).contains(&az));
        // Axes are orthonormal.
        assert!(
            close(h.east.dot(h.north), 0.0, 1e-12)
                && close(h.east.cross(h.north).dot(h.up), 1.0, 1e-12)
        );
    }

    #[test]
    fn celestial_frame_makes_altitude_equal_declination() {
        let h = Horizon::celestial();
        let (_, alt) = h.azalt(radec_to_vec(123.0, -40.0));
        assert!(close(alt, -40.0, 1e-9));
        assert!(close(h.east.cross(h.north).dot(h.up), 1.0, 1e-12));
    }

    #[test]
    fn star_colours_run_from_blue_through_white_to_orange() {
        let blue = bv_to_rgb(Some(-0.3));
        let sun = bv_to_rgb(Some(0.65));
        let red = bv_to_rgb(Some(1.8));
        assert!(blue[2] > blue[0], "hot stars are blue: {blue:?}");
        assert!(red[0] > red[2] + 80, "cool stars are red: {red:?}");
        assert!(
            sun[0] > 240 && sun[1] > 200,
            "Sun-like is near white: {sun:?}"
        );
        assert_eq!(bv_to_rgb(None), sun, "unknown colour is Sun-like");
        assert_eq!(bv_to_rgb(Some(f32::NAN)).len(), 3, "NaN does not panic");
    }

    #[test]
    fn unit_constants_are_consistent() {
        assert!(close(KM_PER_PC, 3.085_677_581e13, 1e7));
        assert!(close(AU_PC * 206_264.806, 1.0, 1e-6));
    }

    #[test]
    fn zero_vector_direction_is_total() {
        assert_eq!(vec_to_radec(DVec3::ZERO), (0.0, 0.0));
    }
}
