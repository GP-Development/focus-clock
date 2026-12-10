//! Persisted panel layout (M5, ADR-0010): normalised rectangles plus the pure geometry used to edit them.
//!
//! Everything here is plain data and arithmetic — no GUI types — so the validation that protects the config file
//! and the move/resize rules used by the editor are unit-tested without a window. Rectangles are fractions of the
//! dashboard *band* (the area between the status bar and the key-hint bar), `0.0..=1.0` on both axes.

use serde::{Deserialize, Serialize};

use crate::schema::{Correction, correction};

/// Editing snaps to this fraction of the band (1/40): keeps files human-readable and layouts tidy.
pub const GRID: f64 = 0.025;
/// Smallest panel width (fraction of the band).
pub const MIN_W: f64 = 0.10;
/// Smallest panel height (fraction of the band).
pub const MIN_H: f64 = 0.15;

/// A rectangle in band-relative units.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct NormRect {
    /// Left edge, `0..=1-w`.
    pub x: f64,
    /// Top edge, `0..=1-h`.
    pub y: f64,
    /// Width, [`MIN_W`]`..=1`.
    pub w: f64,
    /// Height, [`MIN_H`]`..=1`.
    pub h: f64,
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn snap(v: f64) -> f64 {
    round4((v / GRID).round() * GRID)
}

impl NormRect {
    /// Creates a rectangle (not validated; see [`NormRect::sanitized`]).
    #[must_use]
    pub const fn new(x: f64, y: f64, w: f64, h: f64) -> Self {
        Self { x, y, w, h }
    }

    /// Whether every component is finite and the rectangle lies inside the band with at least the minimum size.
    #[must_use]
    pub fn is_valid(&self) -> bool {
        *self == self.sanitized(Self::new(0.0, 0.0, 1.0, 1.0))
    }

    /// A repaired copy: non-finite components take `fallback`'s, sizes are clamped to
    /// [`MIN_W`]/[`MIN_H`]`..=1`, the position is moved inside the band, values are rounded to 4 decimals.
    #[must_use]
    pub fn sanitized(self, fallback: Self) -> Self {
        let pick = |v: f64, f: f64| if v.is_finite() { v } else { f };
        let w = round4(pick(self.w, fallback.w).clamp(MIN_W, 1.0));
        let h = round4(pick(self.h, fallback.h).clamp(MIN_H, 1.0));
        let x = round4(pick(self.x, fallback.x).clamp(0.0, 1.0 - w));
        let y = round4(pick(self.y, fallback.y).clamp(0.0, 1.0 - h));
        Self { x, y, w, h }
    }

    /// Moved by `(dx, dy)` (band fractions), snapped to the grid and kept inside the band.
    #[must_use]
    pub fn moved_by(self, dx: f64, dy: f64) -> Self {
        let moved = Self {
            x: snap(self.x + finite(dx)),
            y: snap(self.y + finite(dy)),
            ..self
        };
        moved.sanitized(self)
    }

    /// Grown by `(dw, dh)` (negative shrinks) keeping the top-left corner, snapped and clamped.
    #[must_use]
    pub fn resized_by(self, dw: f64, dh: f64) -> Self {
        // Grow only up to the band edge: the corner stays where it is (sanitising alone would slide the panel).
        let resized = Self {
            w: snap(self.w + finite(dw)).min((1.0 - self.x).max(MIN_W)),
            h: snap(self.h + finite(dh)).min((1.0 - self.y).max(MIN_H)),
            ..self
        };
        resized.sanitized(self)
    }
}

fn finite(v: f64) -> f64 {
    if v.is_finite() { v } else { 0.0 }
}

/// The panels that can be arranged on the Clock page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PanelId {
    /// The big clock.
    Clock,
    /// The telemetry column.
    Telemetry,
    /// The ASCII artwork column.
    Ascii,
}

impl PanelId {
    /// All panels in stacking order (first = bottom).
    pub const ALL: [Self; 3] = [Self::Clock, Self::Telemetry, Self::Ascii];

    /// Upper-case label for the editor.
    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Clock => "CLOCK",
            Self::Telemetry => "TELEMETRY",
            Self::Ascii => "ORBITAL VIEW",
        }
    }
}

/// How the Clock page is arranged.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum LayoutMode {
    /// The built-in responsive layout (columns drop out on narrow windows).
    #[default]
    Auto,
    /// The saved rectangles below, used as given (scaled with the window).
    Custom,
}

/// `[layout]` in `config.toml`.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LayoutConfig {
    /// Auto or custom.
    pub mode: LayoutMode,
    /// Clock rectangle (used when `mode = "custom"`).
    pub clock: NormRect,
    /// Telemetry rectangle.
    pub telemetry: NormRect,
    /// ASCII rectangle.
    pub ascii: NormRect,
}

impl Default for LayoutConfig {
    fn default() -> Self {
        Self {
            mode: LayoutMode::Auto,
            clock: NormRect::new(0.18, 0.0, 0.62, 1.0),
            telemetry: NormRect::new(0.0, 0.0, 0.17, 1.0),
            ascii: NormRect::new(0.81, 0.0, 0.19, 1.0),
        }
    }
}

impl LayoutConfig {
    /// The saved rectangle for `id`.
    #[must_use]
    pub fn rect(&self, id: PanelId) -> NormRect {
        match id {
            PanelId::Clock => self.clock,
            PanelId::Telemetry => self.telemetry,
            PanelId::Ascii => self.ascii,
        }
    }

    /// Replaces the saved rectangle for `id` (sanitised).
    pub fn set_rect(&mut self, id: PanelId, rect: NormRect) {
        let fallback = Self::default().rect(id);
        let rect = rect.sanitized(fallback);
        match id {
            PanelId::Clock => self.clock = rect,
            PanelId::Telemetry => self.telemetry = rect,
            PanelId::Ascii => self.ascii = rect,
        }
    }

    /// Back to the built-in responsive layout.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Repairs every rectangle in place, recording what changed.
    pub fn validate(&mut self, out: &mut Vec<Correction>) {
        let d = Self::default();
        for (id, name) in [
            (PanelId::Clock, "layout.clock"),
            (PanelId::Telemetry, "layout.telemetry"),
            (PanelId::Ascii, "layout.ascii"),
        ] {
            let was = self.rect(id);
            let now = was.sanitized(d.rect(id));
            if was != now {
                out.push(correction(
                    name,
                    "rectangle outside 0..=1 or too small; clamped into the layout area",
                ));
                self.set_rect(id, now);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_and_inside_the_band() {
        let d = LayoutConfig::default();
        for id in PanelId::ALL {
            assert!(d.rect(id).is_valid(), "{id:?}");
        }
        assert_eq!(d.mode, LayoutMode::Auto);
    }

    #[test]
    fn sanitize_clamps_hostile_values() {
        let f = NormRect::new(0.1, 0.1, 0.5, 0.5);
        let bad = [
            NormRect::new(f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::NAN),
            NormRect::new(-5.0, -5.0, 0.0, 0.0),
            NormRect::new(9e300, 9e300, 9e300, 9e300),
            NormRect::new(0.95, 0.95, 0.5, 0.5),
        ];
        for r in bad {
            let s = r.sanitized(f);
            assert!(s.is_valid(), "{r:?} -> {s:?}");
            assert!(s.x >= 0.0 && s.x + s.w <= 1.0 + 1e-9);
            assert!(s.y >= 0.0 && s.y + s.h <= 1.0 + 1e-9);
            assert!(s.w >= MIN_W && s.h >= MIN_H);
        }
        // Non-finite components come from the fallback.
        let s = NormRect::new(f64::NAN, 0.2, 0.3, 0.3).sanitized(f);
        assert!((s.x - 0.1).abs() < 1e-9);
    }

    #[test]
    fn moves_snap_to_the_grid_and_stay_inside() {
        let r = NormRect::new(0.1, 0.1, 0.4, 0.4);
        let m = r.moved_by(0.013, -0.2);
        assert_eq!(m, NormRect::new(0.125, 0.0, 0.4, 0.4));
        let far = r.moved_by(10.0, 10.0);
        assert!((far.x + far.w - 1.0).abs() < 1e-9 && (far.y + far.h - 1.0).abs() < 1e-9);
        assert_eq!(r.moved_by(f64::NAN, f64::INFINITY), r.moved_by(0.0, 0.0));
    }

    #[test]
    fn resizes_snap_clamp_and_keep_the_corner() {
        let r = NormRect::new(0.5, 0.5, 0.3, 0.3);
        let g = r.resized_by(0.9, 0.9);
        assert!((g.x - 0.5).abs() < 1e-9 && (g.x + g.w - 1.0).abs() < 1e-9);
        let s = r.resized_by(-5.0, -5.0);
        assert_eq!((s.w, s.h), (MIN_W, MIN_H));
    }

    #[test]
    fn grid_values_have_short_decimals() {
        let mut r = NormRect::new(0.0, 0.0, 0.3, 0.3);
        for _ in 0..7 {
            r = r.moved_by(GRID, GRID);
        }
        assert_eq!(r.x, 0.175);
        assert_eq!(r.y, 0.175);
    }

    #[test]
    fn config_validate_reports_and_repairs() {
        let mut l = LayoutConfig {
            mode: LayoutMode::Custom,
            ascii: NormRect::new(2.0, 2.0, 0.0, 0.0),
            ..LayoutConfig::default()
        };
        let mut out = Vec::new();
        l.validate(&mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].field, "layout.ascii");
        assert!(l.ascii.is_valid());
        let mut again = Vec::new();
        l.validate(&mut again);
        assert!(again.is_empty(), "validation must be idempotent");
    }

    #[test]
    fn reset_restores_auto() {
        let mut l = LayoutConfig {
            mode: LayoutMode::Custom,
            clock: NormRect::new(0.5, 0.5, 0.2, 0.2),
            ..LayoutConfig::default()
        };
        l.reset();
        assert_eq!(l, LayoutConfig::default());
    }
}
