//! Cameras and projection.
//!
//! Two interaction models share one [`View`]:
//! * [`Sky`] — first-person from the observer: azimuth/altitude look direction (horizon stays level) and a field of
//!   view. With no location the "horizon" is the celestial equator ([`Horizon::celestial`]).
//! * [`Orbit`] — free orbit around a target with **logarithmic** zoom from ~3 000 km to 10 Gpc, in the ecliptic or
//!   Galactic frame (so the Solar System lies flat and the Milky Way lies flat, respectively).
//!
//! All maths is `f64`; the GPU gets per-layer `f32` matrices built **relative to the eye** ([`View::layer_matrix`]),
//! which keeps vertices precise at every scale.

use glam::{DMat3, DMat4, DVec3};

use crate::coords::{
    AU_PC, Horizon, LY_PER_PC, SUN_GC_PC, ecliptic_pole, galactic_centre_dir,
    galactic_to_equatorial,
};

/// Smallest/largest orbit distance, parsecs.
pub const MIN_DIST_PC: f64 = 1.0e-10;
/// Largest orbit distance, parsecs.
pub const MAX_DIST_PC: f64 = 1.0e10;
/// Field-of-view limits for the sky camera, degrees (vertical).
pub const MIN_FOV_DEG: f64 = 1.0;
/// Field-of-view upper limit, degrees.
pub const MAX_FOV_DEG: f64 = 120.0;
const PITCH_LIMIT: f64 = 1.553; // ~89°

/// A point on screen with its distance from the eye.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    /// Pixels from the viewport's left edge.
    pub x: f32,
    /// Pixels from the viewport's top edge.
    pub y: f32,
    /// Distance along the view axis, parsecs.
    pub depth_pc: f64,
}

/// A camera pose plus viewport; builds matrices and projects points.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct View {
    eye: DVec3,
    right: DVec3,
    up: DVec3,
    fwd: DVec3,
    fov_y: f64,
    width: f64,
    height: f64,
    near: f64,
}

impl View {
    /// Builds a view. `up_hint` need not be perpendicular to `fwd`; degenerate input falls back to a valid basis.
    #[must_use]
    pub fn new(
        eye: DVec3,
        fwd: DVec3,
        up_hint: DVec3,
        fov_y_deg: f64,
        width_px: f32,
        height_px: f32,
        near: f64,
    ) -> Self {
        let fwd = fwd.try_normalize().unwrap_or(DVec3::X);
        let mut right = fwd
            .cross(up_hint)
            .try_normalize()
            .unwrap_or_else(|| fwd.any_orthonormal_vector());
        if !right.is_finite() {
            right = DVec3::Y;
        }
        let up = right.cross(fwd);
        Self {
            eye,
            right,
            up,
            fwd,
            fov_y: fov_y_deg.clamp(MIN_FOV_DEG, MAX_FOV_DEG).to_radians(),
            width: f64::from(width_px.max(1.0)),
            height: f64::from(height_px.max(1.0)),
            near: if near.is_finite() && near > 0.0 {
                near
            } else {
                1.0e-9
            },
        }
    }

    /// Eye position, world parsecs.
    #[must_use]
    pub fn eye(&self) -> DVec3 {
        self.eye
    }

    /// View direction.
    #[must_use]
    pub fn forward(&self) -> DVec3 {
        self.fwd
    }

    /// Viewport size in pixels.
    #[must_use]
    pub fn size(&self) -> (f32, f32) {
        (self.width as f32, self.height as f32)
    }

    /// Vertical field of view, degrees.
    #[must_use]
    pub fn fov_y_deg(&self) -> f64 {
        self.fov_y.to_degrees()
    }

    /// Focal length in pixels (pixels per unit of `x/z`).
    #[must_use]
    pub fn focal_px(&self) -> f64 {
        0.5 * self.height / (0.5 * self.fov_y).tan()
    }

    /// Projects a world point; `None` when it is behind the eye.
    #[must_use]
    pub fn project(&self, p: DVec3) -> Option<Screen> {
        let rel = p - self.eye;
        let z = rel.dot(self.fwd);
        if z.is_nan() || z <= 0.0 || !z.is_finite() {
            return None;
        }
        let f = self.focal_px();
        let x = self.width * 0.5 + rel.dot(self.right) / z * f;
        let y = self.height * 0.5 - rel.dot(self.up) / z * f;
        (x.is_finite() && y.is_finite()).then_some(Screen {
            x: x as f32,
            y: y as f32,
            depth_pc: z,
        })
    }

    /// World direction through a pixel.
    #[must_use]
    pub fn pixel_direction(&self, x: f32, y: f32) -> DVec3 {
        let f = self.focal_px();
        let dx = (f64::from(x) - self.width * 0.5) / f;
        let dy = (self.height * 0.5 - f64::from(y)) / f;
        (self.fwd + self.right * dx + self.up * dy).normalize_or_zero()
    }

    /// Column-major `f32` matrix mapping a cloud's vertices (its own units, relative to its origin) to clip space.
    #[must_use]
    pub fn layer_matrix(&self, origin_pc: DVec3, unit_pc: f64) -> [f32; 16] {
        // View rotation: rows are right, up, −forward (right-handed, looking down −Z).
        let (r, u, f) = (self.right, self.up, -self.fwd);
        let rot = DMat4::from_cols(
            glam::DVec4::new(r.x, u.x, f.x, 0.0),
            glam::DVec4::new(r.y, u.y, f.y, 0.0),
            glam::DVec4::new(r.z, u.z, f.z, 0.0),
            glam::DVec4::W,
        );
        // Perspective, right-handed, clip depth 0..1 (wgpu).
        let (near, far) = (self.near, 1.0e13);
        let t = 1.0 / (0.5 * self.fov_y).tan();
        let proj = DMat4::from_cols(
            glam::DVec4::new(t / (self.width / self.height), 0.0, 0.0, 0.0),
            glam::DVec4::new(0.0, t, 0.0, 0.0),
            glam::DVec4::new(0.0, 0.0, far / (near - far), -1.0),
            glam::DVec4::new(0.0, 0.0, near * far / (near - far), 0.0),
        );
        let m = proj
            * rot
            * DMat4::from_translation(origin_pc - self.eye)
            * DMat4::from_scale(DVec3::splat(unit_pc));
        let c = m.to_cols_array();
        c.map(|v| v as f32)
    }

    /// `(origin − eye) / unit`: the shader adds this to a vertex to get its eye-relative position in cloud units.
    #[must_use]
    pub fn layer_rel(&self, origin_pc: DVec3, unit_pc: f64) -> [f32; 3] {
        let v = (origin_pc - self.eye) / unit_pc;
        [v.x as f32, v.y as f32, v.z as f32]
    }
}

/// Which pole is "up" for the orbit camera.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpFrame {
    /// Ecliptic north up (Solar System lies flat).
    Ecliptic,
    /// Galactic north up (the Milky Way lies flat).
    Galactic,
}

impl UpFrame {
    fn basis(self) -> DMat3 {
        match self {
            Self::Ecliptic => {
                let z = ecliptic_pole();
                let x = DVec3::X;
                DMat3::from_cols(x, z.cross(x), z)
            }
            Self::Galactic => galactic_to_equatorial(),
        }
    }
}

/// The zoom ladder (keys `1`–`6`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scale {
    /// The night sky from the observer.
    Sky,
    /// The Solar System.
    Solar,
    /// The neighbourhood of stars.
    Stars,
    /// The whole Milky Way.
    Galaxy,
    /// The Local Group of galaxies.
    LocalGroup,
    /// The large-scale structure of the universe.
    Cosmos,
}

impl Scale {
    /// All rungs, nearest first.
    pub const ALL: [Self; 6] = [
        Self::Sky,
        Self::Solar,
        Self::Stars,
        Self::Galaxy,
        Self::LocalGroup,
        Self::Cosmos,
    ];

    /// Upper-case label.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Sky => "SKY",
            Self::Solar => "SOLAR SYSTEM",
            Self::Stars => "NEIGHBOURHOOD",
            Self::Galaxy => "MILKY WAY",
            Self::LocalGroup => "LOCAL GROUP",
            Self::Cosmos => "COSMIC WEB",
        }
    }
}

/// Free orbit camera with logarithmic zoom and smooth fly-to.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Orbit {
    /// Current look-at point, world parsecs.
    pub target: DVec3,
    /// `ln(distance in pc)`.
    pub log_dist: f64,
    /// Rotation about the up axis, radians.
    pub yaw: f64,
    /// Elevation above the equator of the up-frame, radians.
    pub pitch: f64,
    /// Up-frame.
    pub frame: UpFrame,
    /// Vertical field of view, degrees.
    pub fov_deg: f64,
    goal_target: DVec3,
    goal_log_dist: f64,
}

impl Orbit {
    /// Camera for one rung of the ladder (`Sky` maps to the Solar rung: the sky camera is separate).
    #[must_use]
    pub fn preset(scale: Scale) -> Self {
        let gc = galactic_centre_dir() * SUN_GC_PC;
        let (frame, target, dist_pc, pitch) = match scale {
            Scale::Sky | Scale::Solar => (UpFrame::Ecliptic, DVec3::ZERO, 70.0 * AU_PC, 0.55),
            Scale::Stars => (UpFrame::Galactic, DVec3::ZERO, 45.0, 0.45),
            Scale::Galaxy => (UpFrame::Galactic, gc, 42_000.0, 0.85),
            Scale::LocalGroup => (
                UpFrame::Galactic,
                crate::coords::radec_to_vec(10.685, 41.269) * 389_000.0,
                1.9e6,
                0.6,
            ),
            Scale::Cosmos => (UpFrame::Galactic, DVec3::ZERO, 2.4e9, 0.5),
        };
        Self {
            target,
            log_dist: dist_pc.ln(),
            yaw: 0.6,
            pitch,
            frame,
            fov_deg: 50.0,
            goal_target: target,
            goal_log_dist: dist_pc.ln(),
        }
    }

    /// Distance from the target, parsecs.
    #[must_use]
    pub fn distance_pc(&self) -> f64 {
        self.log_dist.exp()
    }

    fn dir(&self) -> DVec3 {
        let b = self.frame.basis();
        let (sy, cy) = self.yaw.sin_cos();
        let (sp, cp) = self.pitch.sin_cos();
        b.x_axis * (cp * cy) + b.y_axis * (cp * sy) + b.z_axis * sp
    }

    /// The view for a viewport.
    #[must_use]
    pub fn view(&self, width_px: f32, height_px: f32) -> View {
        let d = self.distance_pc();
        let eye = self.target + self.dir() * d;
        View::new(
            eye,
            -self.dir(),
            self.frame.basis().z_axis,
            self.fov_deg,
            width_px,
            height_px,
            d * 1.0e-3,
        )
    }

    /// Mouse drag in pixels: rotates the orbit.
    pub fn drag(&mut self, dx_px: f32, dy_px: f32) {
        self.yaw = (self.yaw - f64::from(dx_px) * 0.006).rem_euclid(std::f64::consts::TAU);
        self.pitch = (self.pitch + f64::from(dy_px) * 0.006).clamp(-PITCH_LIMIT, PITCH_LIMIT);
    }

    /// Keyboard rotation in radians.
    pub fn rotate(&mut self, dyaw: f64, dpitch: f64) {
        if dyaw.is_finite() && dpitch.is_finite() {
            self.yaw = (self.yaw + dyaw).rem_euclid(std::f64::consts::TAU);
            self.pitch = (self.pitch + dpitch).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        }
    }

    /// Zooms by `steps` (positive = closer); one step is a factor of `e^0.18`.
    pub fn zoom(&mut self, steps: f64) {
        if steps.is_finite() {
            self.goal_log_dist =
                (self.goal_log_dist - steps * 0.18).clamp(MIN_DIST_PC.ln(), MAX_DIST_PC.ln());
        }
    }

    /// Flies to a point at a viewing distance.
    pub fn fly_to(&mut self, target: DVec3, dist_pc: f64) {
        if target.is_finite() && dist_pc.is_finite() && dist_pc > 0.0 {
            self.goal_target = target;
            self.goal_log_dist = dist_pc.clamp(MIN_DIST_PC, MAX_DIST_PC).ln();
        }
    }

    /// Moves the goal (and, when the camera has arrived, the camera) so a moving body stays centred.
    pub fn follow(&mut self, target: DVec3) {
        if target.is_finite() {
            self.goal_target = target;
            if (self.goal_target - self.target).length() < self.distance_pc() * 0.5 {
                self.target = target;
            }
        }
    }

    /// Jumps instantly to a rung.
    pub fn jump(&mut self, scale: Scale) {
        *self = Self::preset(scale);
    }

    /// Eases the camera toward its goals. `dt` in seconds (clamped).
    pub fn update(&mut self, dt: f64) {
        let k = 1.0 - (-dt.clamp(0.0, 0.25) * 6.0).exp();
        self.log_dist += (self.goal_log_dist - self.log_dist) * k;
        self.target += (self.goal_target - self.target) * k;
        if (self.goal_log_dist - self.log_dist).abs() < 1e-6 {
            self.log_dist = self.goal_log_dist;
        }
    }

    /// Whether the camera is still travelling.
    #[must_use]
    pub fn moving(&self) -> bool {
        (self.goal_log_dist - self.log_dist).abs() > 1e-4
            || (self.goal_target - self.target).length() > self.distance_pc() * 1e-4
    }
}

/// First-person camera on the observer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sky {
    /// Azimuth of the view direction, degrees from north through east.
    pub az_deg: f64,
    /// Altitude of the view direction, degrees.
    pub alt_deg: f64,
    /// Vertical field of view, degrees.
    pub fov_deg: f64,
}

impl Default for Sky {
    fn default() -> Self {
        Self {
            az_deg: 180.0,
            alt_deg: 35.0,
            fov_deg: 70.0,
        }
    }
}

impl Sky {
    /// The view from `eye` (the observer's position in the world frame).
    #[must_use]
    pub fn view(&self, horizon: &Horizon, eye: DVec3, width_px: f32, height_px: f32) -> View {
        View::new(
            eye,
            horizon.direction(self.az_deg, self.alt_deg),
            horizon.up,
            self.fov_deg,
            width_px,
            height_px,
            1.0e-9,
        )
    }

    /// Drag in pixels: the sky follows the pointer.
    pub fn drag(&mut self, dx_px: f32, dy_px: f32, height_px: f32) {
        let per_px = self.fov_deg / f64::from(height_px.max(1.0));
        self.az_deg = (self.az_deg - f64::from(dx_px) * per_px).rem_euclid(360.0);
        self.alt_deg = (self.alt_deg + f64::from(dy_px) * per_px).clamp(-89.0, 89.0);
    }

    /// Keyboard pan in degrees.
    pub fn pan(&mut self, daz: f64, dalt: f64) {
        if daz.is_finite() && dalt.is_finite() {
            self.az_deg = (self.az_deg + daz).rem_euclid(360.0);
            self.alt_deg = (self.alt_deg + dalt).clamp(-89.0, 89.0);
        }
    }

    /// Zoom by `steps` (positive = narrower field of view).
    pub fn zoom(&mut self, steps: f64) {
        if steps.is_finite() {
            self.fov_deg = (self.fov_deg * (-steps * 0.12).exp()).clamp(MIN_FOV_DEG, MAX_FOV_DEG);
        }
    }

    /// Points the camera at a world direction.
    pub fn look_at(&mut self, horizon: &Horizon, dir: DVec3) {
        let (az, alt) = horizon.azalt(dir);
        self.az_deg = az;
        self.alt_deg = alt.clamp(-89.0, 89.0);
    }
}

/// `1.2 AU`, `3.4 LY`, `12 KLY`… for a distance in parsecs (compact, for the scale read-out).
#[must_use]
pub fn format_length(pc: f64) -> String {
    if !pc.is_finite() || pc < 0.0 {
        return "—".to_owned();
    }
    let km = pc * crate::coords::KM_PER_PC;
    let au = pc / AU_PC;
    let ly = pc * LY_PER_PC;
    let g = |v: f64| {
        if v >= 100.0 {
            format!("{v:.0}")
        } else if v >= 10.0 {
            format!("{v:.1}")
        } else {
            format!("{v:.2}")
        }
    };
    if km < 5.0e6 {
        format!("{} KM", g(km))
    } else if au < 3_000.0 {
        format!("{} AU", g(au))
    } else if ly < 1_000.0 {
        format!("{} LY", g(ly))
    } else if ly < 1.0e6 {
        format!("{} KLY", g(ly / 1.0e3))
    } else if ly < 1.0e9 {
        format!("{} MLY", g(ly / 1.0e6))
    } else {
        format!("{} GLY", g(ly / 1.0e9))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::coords::radec_to_vec;

    fn close(a: f64, b: f64, tol: f64) -> bool {
        (a - b).abs() <= tol
    }

    #[test]
    fn centre_of_the_view_projects_to_the_centre_of_the_viewport() {
        let v = View::new(
            DVec3::new(1.0, 2.0, 3.0),
            DVec3::Y,
            DVec3::Z,
            60.0,
            800.0,
            600.0,
            1e-3,
        );
        let s = v.project(DVec3::new(1.0, 12.0, 3.0)).expect("in front");
        assert!(close(f64::from(s.x), 400.0, 1e-3) && close(f64::from(s.y), 300.0, 1e-3));
        assert!(close(s.depth_pc, 10.0, 1e-9));
        assert!(
            v.project(DVec3::new(1.0, -5.0, 3.0)).is_none(),
            "behind the eye"
        );
    }

    #[test]
    fn half_the_fov_lands_on_the_viewport_edge() {
        let v = View::new(DVec3::ZERO, DVec3::X, DVec3::Z, 60.0, 600.0, 600.0, 1e-3);
        let edge = DVec3::new(1.0, 0.0, 30f64.to_radians().tan());
        let s = v.project(edge).expect("in front");
        assert!(close(f64::from(s.y), 0.0, 1e-3), "{}", s.y);
        // Up is up: a point above the axis has a smaller y.
        assert!(
            v.project(DVec3::new(1.0, 0.0, 0.1))
                .map_or(0.0, |s| f64::from(s.y))
                < 300.0
        );
        // Right of the axis (fwd × up = right): +X forward, +Z up ⇒ right is −Y.
        assert!(
            v.project(DVec3::new(1.0, -0.1, 0.0))
                .map_or(0.0, |s| f64::from(s.x))
                > 300.0
        );
    }

    #[test]
    fn pixel_direction_inverts_projection() {
        let v = View::new(
            DVec3::ZERO,
            DVec3::new(1.0, 1.0, 0.3),
            DVec3::Z,
            70.0,
            900.0,
            500.0,
            1e-3,
        );
        for p in [DVec3::new(5.0, 6.0, 2.0), DVec3::new(9.0, 3.0, 4.0)] {
            let s = v.project(p).expect("front");
            let d = v.pixel_direction(s.x, s.y);
            assert!(d.dot(p.normalize()) > 0.999_999, "{d:?}");
        }
    }

    #[test]
    fn layer_matrix_agrees_with_cpu_projection() {
        let v = View::new(
            DVec3::new(0.2, -0.1, 0.05),
            DVec3::new(1.0, 0.4, -0.2),
            DVec3::Z,
            55.0,
            800.0,
            600.0,
            1e-4,
        );
        let (origin, unit) = (DVec3::new(10.0, 3.0, 1.0), 2.5);
        let m = v.layer_matrix(origin, unit);
        let local = [1.2f32, 0.7, -0.4];
        let world = origin
            + DVec3::new(
                f64::from(local[0]),
                f64::from(local[1]),
                f64::from(local[2]),
            ) * unit;
        let s = v.project(world).expect("front");
        // Apply the column-major matrix by hand.
        let clip = |r: usize| {
            f64::from(m[r]) * f64::from(local[0])
                + f64::from(m[4 + r]) * f64::from(local[1])
                + f64::from(m[8 + r]) * f64::from(local[2])
                + f64::from(m[12 + r])
        };
        let (cx, cy, cw) = (clip(0), clip(1), clip(3));
        let px = (cx / cw * 0.5 + 0.5) * 800.0;
        let py = (0.5 - cy / cw * 0.5) * 600.0;
        assert!(
            close(px, f64::from(s.x), 0.05) && close(py, f64::from(s.y), 0.05),
            "{px},{py} vs {},{}",
            s.x,
            s.y
        );
        // rel + local is the eye-relative vector in cloud units.
        let rel = v.layer_rel(origin, unit);
        let r = DVec3::new(
            f64::from(rel[0] + local[0]),
            f64::from(rel[1] + local[1]),
            f64::from(rel[2] + local[2]),
        ) * unit;
        assert!((r - (world - v.eye())).length() < 1e-5);
    }

    #[test]
    fn orbit_zoom_is_clamped_and_logarithmic() {
        let mut o = Orbit::preset(Scale::Stars);
        for _ in 0..10_000 {
            o.zoom(5.0);
            o.update(0.1);
        }
        assert!(close(o.distance_pc(), MIN_DIST_PC, MIN_DIST_PC * 0.01));
        for _ in 0..10_000 {
            o.zoom(-5.0);
            o.update(0.1);
        }
        assert!(close(o.distance_pc() / MAX_DIST_PC, 1.0, 1e-6));
        o.zoom(f64::NAN);
        o.fly_to(DVec3::new(f64::NAN, 0.0, 0.0), 5.0);
        assert!(o.target.is_finite());
    }

    #[test]
    fn orbit_drag_never_flips_over_the_pole() {
        let mut o = Orbit::preset(Scale::Solar);
        for _ in 0..200 {
            o.drag(3.0, 40.0);
        }
        assert!(o.pitch <= PITCH_LIMIT + 1e-12);
        let v = o.view(800.0, 600.0);
        assert!(v.eye().is_finite() && v.forward().is_finite());
    }

    #[test]
    fn fly_to_arrives() {
        let mut o = Orbit::preset(Scale::Stars);
        o.fly_to(DVec3::new(3.0, 4.0, 0.0), 2.0);
        assert!(o.moving());
        for _ in 0..600 {
            o.update(1.0 / 60.0);
        }
        assert!(!o.moving(), "settles");
        assert!(
            (o.target - DVec3::new(3.0, 4.0, 0.0)).length() < 1e-3
                && close(o.distance_pc(), 2.0, 1e-3)
        );
    }

    #[test]
    fn solar_preset_sees_the_sun_at_the_centre_and_galaxy_preset_sees_the_galaxy() {
        let o = Orbit::preset(Scale::Solar);
        let s = o
            .view(800.0, 600.0)
            .project(DVec3::ZERO)
            .expect("sun in front");
        assert!(close(f64::from(s.x), 400.0, 1e-3) && close(f64::from(s.y), 300.0, 1e-3));
        let g = Orbit::preset(Scale::Galaxy);
        assert!((g.target.length() - SUN_GC_PC).abs() < 1.0);
    }

    #[test]
    fn sky_camera_looks_where_it_says_and_keeps_the_horizon_level() {
        let h = Horizon::new(51.5, -0.1, 2_460_000.5);
        let sky = Sky {
            az_deg: 90.0,
            alt_deg: 20.0,
            fov_deg: 60.0,
        };
        let v = sky.view(&h, DVec3::ZERO, 800.0, 600.0);
        let (az, alt) = h.azalt(v.forward());
        assert!(close(az, 90.0, 1e-6) && close(alt, 20.0, 1e-6));
        // The zenith projects straight above the centre column, never sideways (level horizon).
        let z = v
            .project(h.up * 10.0)
            .expect("zenith in front at 20° altitude, 60° fov");
        assert!(close(f64::from(z.x), 400.0, 1e-2), "zenith x={}", z.x);
    }

    #[test]
    fn sky_drag_and_zoom_are_bounded() {
        let mut s = Sky::default();
        for _ in 0..500 {
            s.drag(50.0, 80.0, 600.0);
            s.zoom(3.0);
        }
        assert!(s.alt_deg <= 89.0 && s.fov_deg >= MIN_FOV_DEG);
        for _ in 0..500 {
            s.zoom(-3.0);
        }
        assert!(s.fov_deg <= MAX_FOV_DEG);
        let h = Horizon::celestial();
        s.look_at(&h, radec_to_vec(40.0, 30.0));
        assert!(close(s.alt_deg, 30.0, 1e-6));
    }

    #[test]
    fn degenerate_views_do_not_produce_nan() {
        let v = View::new(
            DVec3::ZERO,
            DVec3::ZERO,
            DVec3::ZERO,
            0.0,
            0.0,
            0.0,
            f64::NAN,
        );
        assert!(v.focal_px().is_finite());
        let m = v.layer_matrix(DVec3::ZERO, 1.0);
        assert!(m.iter().all(|x| x.is_finite()));
        let v = View::new(DVec3::ZERO, DVec3::Z, DVec3::Z, 60.0, 100.0, 100.0, 1e-3);
        assert!(v.pixel_direction(10.0, 10.0).is_finite());
    }

    #[test]
    fn lengths_read_naturally() {
        assert_eq!(format_length(AU_PC), "1.00 AU");
        assert!(format_length(1.0).ends_with("LY"));
        assert!(format_length(10_000.0).ends_with("KLY"));
        assert!(format_length(1.0e6).ends_with("MLY"));
        assert!(format_length(1.0e10).ends_with("GLY"));
        assert!(format_length(1.0e-9).ends_with("KM"));
        assert_eq!(format_length(f64::NAN), "—");
    }
}
