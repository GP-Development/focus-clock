//! Procedural "orbit" scene: a shaded rotating planet, an orbiting moon, an orbit ring and a twinkling starfield.
//!
//! Pure function of `(params, size, time)`; no randomness source — star placement uses an integer hash,
//! so the same inputs always yield the identical [`Grid`]. The sun direction is supplied by the caller
//! (Focus Clock passes day progress so the terminator sweeps once per day — a visual metaphor, not astronomy).

use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

use crate::grid::Grid;
use crate::ramp::Ramp;

/// Tunable parameters for [`OrbitScene`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OrbitParams {
    /// Direction of the sun as an angle in radians (`0` = from the right, `π/2` = from the viewer).
    pub sun_angle: f32,
    /// Width ÷ height of a character cell (≈ 0.5–0.6 for monospace fonts) so circles look round.
    pub cell_aspect: f32,
    /// Star density: roughly one star per `star_period` cells.
    pub star_period: u32,
    /// Planet radius as a fraction of the half-extent of the panel.
    pub planet_radius: f32,
}

impl Default for OrbitParams {
    fn default() -> Self {
        Self {
            sun_angle: 1.0,
            cell_aspect: 0.55,
            star_period: 23,
            planet_radius: 0.46,
        }
    }
}

/// Renders the scene into a [`Grid`].
#[derive(Debug, Clone)]
pub struct OrbitScene {
    ramp: Ramp,
}

impl Default for OrbitScene {
    fn default() -> Self {
        Self {
            ramp: Ramp::standard(),
        }
    }
}

/// Seed values so independent hash streams do not correlate.
const SEED_STAR_PRESENCE: u32 = 0x9E37_79B9;
const SEED_STAR_PHASE: u32 = 0x85EB_CA6B;
const SEED_STAR_SPEED: u32 = 0xC2B2_AE35;

/// Small, fast, deterministic 2-D integer hash (xorshift-multiply mix).
fn hash2(x: u32, y: u32, seed: u32) -> u32 {
    let mut h = x.wrapping_mul(0x27D4_EB2D) ^ y.wrapping_mul(0x1656_67B1) ^ seed;
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

fn unit(h: u32) -> f32 {
    (h & 0x00FF_FFFF) as f32 / 16_777_216.0
}

impl OrbitScene {
    /// Creates the scene with the standard ASCII ramp.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Creates the scene with a custom shading ramp.
    #[must_use]
    pub fn with_ramp(ramp: Ramp) -> Self {
        Self { ramp }
    }

    /// Renders a `width × height` grid at animation time `time_s` (seconds).
    #[must_use]
    pub fn render(&self, params: &OrbitParams, width: usize, height: usize, time_s: f32) -> Grid {
        let mut grid = Grid::new(width, height);
        if width == 0 || height == 0 {
            return grid;
        }
        let aspect = params.cell_aspect.clamp(0.2, 1.5);
        // Scene units: 1.0 = half of the smaller physical panel dimension.
        let half_w = width as f32 * aspect * 0.5;
        let half_h = height as f32 * 0.5;
        let scale = half_w.min(half_h).max(0.001);

        let planet_r = params.planet_radius.clamp(0.05, 0.9);
        // The sun orbits in the x–z plane. The z term is biased toward the viewer so that even at "midnight" a lit
        // crescent stays visible and the planet never vanishes into the starfield.
        let light = Vec3::new(
            params.sun_angle.cos(),
            0.3,
            0.3 + 0.7 * params.sun_angle.sin(),
        )
        .normalize();

        // Orbit ellipse (tilted) and moon position along it.
        let (orbit_a, orbit_b, tilt) = (planet_r * 1.85, planet_r * 0.7, -0.38_f32);
        let (sin_t, cos_t) = tilt.sin_cos();
        let moon_phase = time_s * 0.32;
        let moon_local = Vec2::new(orbit_a * moon_phase.cos(), orbit_b * moon_phase.sin());
        let moon_pos = Vec2::new(
            moon_local.x * cos_t - moon_local.y * sin_t,
            moon_local.x * sin_t + moon_local.y * cos_t,
        );
        // y grows downwards on screen; sin>0 ⇒ moon is on the near (viewer-facing) half of its orbit.
        let moon_in_front = moon_phase.sin() > 0.0;
        let moon_r = planet_r * 0.26;

        for cy in 0..height {
            for cx in 0..width {
                let p = Vec2::new(
                    (cx as f32 + 0.5 - width as f32 * 0.5) * aspect / scale,
                    (cy as f32 + 0.5 - height as f32 * 0.5) / scale,
                );

                let planet = planet_sample(p, planet_r, light, time_s);
                let moon = moon_sample(p, moon_pos, moon_r, light);

                let cell = if let (Some(l), true) = (moon, moon_in_front) {
                    Some((self.ramp.map(l), l))
                } else if let Some(l) = planet {
                    Some((self.ramp.map(l), l))
                } else if let (Some(l), false) = (moon, moon_in_front) {
                    Some((self.ramp.map(l), l))
                } else {
                    None
                };

                if let Some((ch, l)) = cell {
                    // Keep every lit pixel visible: never map to a blank.
                    let ch = if ch == ' ' { '.' } else { ch };
                    grid.set(cx, cy, ch, 0.25 + 0.75 * l);
                    continue;
                }

                if on_orbit_ring(p, orbit_a, orbit_b, cos_t, sin_t, scale) {
                    grid.set(cx, cy, '·', 0.32);
                    continue;
                }

                if let Some((ch, i)) = star(cx as u32, cy as u32, params.star_period, time_s) {
                    grid.set(cx, cy, ch, i);
                }
            }
        }
        grid
    }
}

/// Lambert-shaded, banded, slowly rotating sphere. Returns luminance `0..=1` inside the disc.
fn planet_sample(p: Vec2, radius: f32, light: Vec3, time_s: f32) -> Option<f32> {
    let q = p / radius;
    let d2 = q.length_squared();
    if d2 > 1.0 {
        return None;
    }
    // Screen-space y points down; flip so +y is "north" on the sphere.
    let n = Vec3::new(q.x, -q.y, (1.0 - d2).sqrt());
    let lambert = n.dot(light).max(0.0);
    let lat = n.y.asin();
    let lon = n.x.atan2(n.z) + time_s * 0.12;
    let bands = 0.82 + 0.18 * (lat * 9.0 + 1.6 * (lon * 3.0).sin()).sin();
    let rim = (1.0 - n.z).powf(3.0) * 0.12;
    Some((0.10 + 0.90 * lambert * bands + rim).clamp(0.0, 1.0))
}

fn moon_sample(p: Vec2, centre: Vec2, radius: f32, light: Vec3) -> Option<f32> {
    let q = (p - centre) / radius;
    let d2 = q.length_squared();
    if d2 > 1.0 {
        return None;
    }
    let n = Vec3::new(q.x, -q.y, (1.0 - d2).sqrt());
    Some((0.12 + 0.88 * n.dot(light).max(0.0)).clamp(0.0, 1.0))
}

fn on_orbit_ring(p: Vec2, a: f32, b: f32, cos_t: f32, sin_t: f32, scale: f32) -> bool {
    // Rotate the point into the ellipse frame (inverse tilt).
    let x = p.x * cos_t + p.y * sin_t;
    let y = -p.x * sin_t + p.y * cos_t;
    let k = (x / a).powi(2) + (y / b).powi(2);
    // Band width of ~0.4 character cell, expressed in the ellipse metric; sample sparsely for a dotted look.
    let width = 0.8 / (scale * a.min(b)).max(1.0);
    (k - 1.0).abs() < width && (y.atan2(x) * 18.0 / TAU).fract().abs() < 0.7
}

fn star(cx: u32, cy: u32, period: u32, time_s: f32) -> Option<(char, f32)> {
    let period = period.max(2);
    if !hash2(cx, cy, SEED_STAR_PRESENCE).is_multiple_of(period) {
        return None;
    }
    let base = 0.25 + 0.55 * unit(hash2(cx, cy, SEED_STAR_PHASE));
    let speed = 0.6 + 2.4 * unit(hash2(cx, cy, SEED_STAR_SPEED));
    let phase = unit(hash2(cx, cy, SEED_STAR_PHASE ^ 1)) * TAU;
    let twinkle = 0.5 + 0.5 * (time_s * speed + phase).sin();
    let intensity = (base * (0.35 + 0.65 * twinkle)).clamp(0.0, 1.0);
    let ch = match intensity {
        i if i > 0.55 => '*',
        i if i > 0.35 => '+',
        i if i > 0.18 => '·',
        _ => '.',
    };
    Some((ch, intensity))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(g: &Grid) -> usize {
        g.rows().flatten().filter(|c| c.ch != ' ').count()
    }

    #[test]
    fn rendering_is_deterministic() {
        let s = OrbitScene::new();
        let p = OrbitParams::default();
        assert_eq!(s.render(&p, 48, 24, 12.5), s.render(&p, 48, 24, 12.5));
    }

    #[test]
    fn output_has_requested_size_and_content() {
        let g = OrbitScene::new().render(&OrbitParams::default(), 40, 20, 3.0);
        assert_eq!((g.width(), g.height()), (40, 20));
        let n = lit(&g);
        assert!(n > 100, "scene should not be nearly empty ({n})");
        assert!(n < 40 * 20, "scene should not be fully covered ({n})");
    }

    #[test]
    fn degenerate_sizes_do_not_panic() {
        let s = OrbitScene::new();
        let p = OrbitParams::default();
        for (w, h) in [(0, 0), (0, 4), (4, 0), (1, 1), (2, 1), (1, 40), (200, 3)] {
            let g = s.render(&p, w, h, 1.0);
            assert_eq!((g.width(), g.height()), (w, h));
        }
    }

    #[test]
    fn sun_angle_changes_the_picture() {
        let s = OrbitScene::new();
        let a = s.render(
            &OrbitParams {
                sun_angle: 0.2,
                ..OrbitParams::default()
            },
            40,
            20,
            0.0,
        );
        let b = s.render(
            &OrbitParams {
                sun_angle: 2.9,
                ..OrbitParams::default()
            },
            40,
            20,
            0.0,
        );
        assert_ne!(a, b);
    }

    #[test]
    fn time_changes_the_picture() {
        let s = OrbitScene::new();
        let p = OrbitParams::default();
        assert_ne!(s.render(&p, 40, 20, 0.0), s.render(&p, 40, 20, 5.0));
    }

    #[test]
    fn planet_is_brighter_on_the_lit_side() {
        // Sun from the right (angle 0): the right edge of the disc is lit, the left edge is dark.
        let light = Vec3::new(1.0, 0.3, 0.3).normalize();
        let right = planet_sample(Vec2::new(0.25, 0.0), 0.36, light, 0.0).unwrap();
        let left = planet_sample(Vec2::new(-0.25, 0.0), 0.36, light, 0.0).unwrap();
        assert!(right > left + 0.2, "right={right} left={left}");
        assert!(planet_sample(Vec2::new(0.9, 0.0), 0.36, light, 0.0).is_none());
    }

    #[test]
    fn intensities_are_in_range() {
        let g = OrbitScene::new().render(&OrbitParams::default(), 60, 30, 77.7);
        assert!(
            g.rows()
                .flatten()
                .all(|c| (0.0..=1.0).contains(&c.intensity))
        );
    }
}
