//! Dashboard layout as a pure function of screen size, visibility flags and the saved layout.
//!
//! Units: egui points. `unit = height / 1080` (clamped, times the theme's text scale) scales everything so the design
//! reads the same from a 720p window to a 4K fullscreen display.
//!
//! Two modes (M5, ADR-0010): [`compute`]/[`compute_with`] is the responsive *auto* layout (columns drop out on
//! narrow windows); [`compute_custom`] places the three Clock-page panels at the user's saved band-relative rectangles.

use egui::{Pos2, Rect, vec2};
use focus_config::{LayoutConfig, NormRect, PanelId};

/// Computed rectangles for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// UI scale factor.
    pub unit: f32,
    /// Top status bar.
    pub status: Rect,
    /// Bottom key-hint bar, if visible.
    pub hints: Option<Rect>,
    /// The area between the status bar and the hint bar; saved rectangles are fractions of it.
    pub band: Rect,
    /// Left (telemetry) column, if visible.
    pub left: Option<Rect>,
    /// Right (ASCII) column, if visible.
    pub right: Option<Rect>,
    /// Central clock area.
    pub center: Rect,
}

/// Inputs besides the screen rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Options {
    /// Show the telemetry panel.
    pub telemetry: bool,
    /// Show the ASCII panel.
    pub ascii: bool,
    /// Show the key-hint bar.
    pub hints: bool,
    /// The theme's text scale (`0.8..=1.5`), multiplied into the UI scale.
    pub scale: f32,
    /// The theme's spacing density (`0.6..=1.6`), multiplied into margins and gaps.
    pub density: f32,
}

impl Options {
    /// Default look (scale and density 1).
    #[must_use]
    pub fn new(telemetry: bool, ascii: bool, hints: bool) -> Self {
        Self {
            telemetry,
            ascii,
            hints,
            scale: 1.0,
            density: 1.0,
        }
    }
}

/// Side columns are dropped (telemetry first kept, ASCII dropped first) when the centre would get narrower than this
/// many design points; the clock must stay legible.
const MIN_CENTER_WIDTH: f32 = 700.0;
/// Smallest UI scale: below this the smallest labels (11 pt × unit) stop being legible.
const MIN_UNIT: f32 = 0.85;
/// Hard bounds for the final scale, whatever a theme asks for.
const ABS_UNIT: (f32, f32) = (0.7, 3.5);

/// UI scale for a screen of the given height.
#[must_use]
pub fn unit_for(height: f32) -> f32 {
    if height.is_finite() {
        (height / 1080.0).clamp(MIN_UNIT, 2.5)
    } else {
        1.0
    }
}

/// UI scale including the theme's text scale.
#[must_use]
pub fn scaled_unit(height: f32, scale: f32) -> f32 {
    let scale = if scale.is_finite() { scale } else { 1.0 };
    (unit_for(height) * scale).clamp(ABS_UNIT.0, ABS_UNIT.1)
}

struct Frame {
    unit: f32,
    gap: f32,
    status: Rect,
    hints: Option<Rect>,
    band: Rect,
}

fn frame(screen: Rect, o: &Options) -> Frame {
    let unit = scaled_unit(screen.height(), o.scale);
    let density = if o.density.is_finite() {
        o.density.clamp(0.6, 1.6)
    } else {
        1.0
    };
    let margin = 18.0 * unit * density;
    let bar_h = 30.0 * unit;
    let gap = 14.0 * unit * density;

    let inner = screen.shrink(margin);
    let status = Rect::from_min_size(inner.min, vec2(inner.width(), bar_h));
    let hints_rect = o.hints.then(|| {
        Rect::from_min_size(
            Pos2::new(inner.min.x, inner.max.y - bar_h),
            vec2(inner.width(), bar_h),
        )
    });
    let top = status.max.y + gap;
    let bottom = hints_rect.map_or(inner.max.y, |h| h.min.y - gap);
    let band = Rect::from_min_max(
        Pos2::new(inner.min.x, top),
        Pos2::new(inner.max.x, bottom.max(top)),
    );
    Frame {
        unit,
        gap,
        status,
        hints: hints_rect,
        band,
    }
}

/// Computes the automatic layout with default look. Columns that do not fit are hidden regardless of their flag.
#[must_use]
pub fn compute(screen: Rect, telemetry: bool, ascii: bool, hints: bool) -> Layout {
    compute_with(screen, &Options::new(telemetry, ascii, hints))
}

/// Computes the automatic layout.
#[must_use]
pub fn compute_with(screen: Rect, o: &Options) -> Layout {
    let Frame {
        unit,
        gap,
        status,
        hints,
        band,
    } = frame(screen, o);

    let left_w = 330.0 * unit;
    let right_w = 380.0 * unit;
    let min_center = MIN_CENTER_WIDTH * unit;
    // Greedy: keep the telemetry column if the centre stays wide enough, then the ASCII column likewise.
    let mut remaining = band.width();
    let show_left = o.telemetry && remaining - left_w - gap >= min_center;
    if show_left {
        remaining -= left_w + gap;
    }
    let show_right = o.ascii && remaining - right_w - gap >= min_center;
    let mut x0 = band.min.x;
    let mut x1 = band.max.x;
    let left = show_left.then(|| {
        let r = Rect::from_min_size(band.min, vec2(left_w, band.height()));
        x0 = r.max.x + gap;
        r
    });
    let right = show_right.then(|| {
        let r = Rect::from_min_size(
            Pos2::new(band.max.x - right_w, band.min.y),
            vec2(right_w, band.height()),
        );
        x1 = r.min.x - gap;
        r
    });
    let center = Rect::from_min_max(Pos2::new(x0, band.min.y), Pos2::new(x1.max(x0), band.max.y));

    Layout {
        unit,
        status,
        hints,
        band,
        left,
        right,
        center,
    }
}

/// The rectangle of `norm` inside `band`.
#[must_use]
pub fn denormalize(band: Rect, norm: NormRect) -> Rect {
    let (bw, bh) = (f64::from(band.width()), f64::from(band.height()));
    Rect::from_min_size(
        Pos2::new(
            band.min.x + (norm.x * bw) as f32,
            band.min.y + (norm.y * bh) as f32,
        ),
        vec2((norm.w * bw) as f32, (norm.h * bh) as f32),
    )
}

/// `rect` expressed as band fractions (sanitised; a degenerate band yields the minimum rectangle).
#[must_use]
pub fn normalize(band: Rect, rect: Rect) -> NormRect {
    let (bw, bh) = (
        f64::from(band.width()).max(1.0),
        f64::from(band.height()).max(1.0),
    );
    NormRect::new(
        f64::from(rect.min.x - band.min.x) / bw,
        f64::from(rect.min.y - band.min.y) / bh,
        f64::from(rect.width()) / bw,
        f64::from(rect.height()) / bh,
    )
    .sanitized(NormRect::new(0.0, 0.0, 1.0, 1.0))
}

/// Computes the user's saved layout: the clock, telemetry and ASCII rectangles are placed inside the band exactly as
/// saved (the visibility flags still apply; the clock is always shown).
#[must_use]
pub fn compute_custom(screen: Rect, o: &Options, saved: &LayoutConfig) -> Layout {
    let f = frame(screen, o);
    let place = |id: PanelId| denormalize(f.band, saved.rect(id));
    Layout {
        unit: f.unit,
        status: f.status,
        hints: f.hints,
        band: f.band,
        left: o.telemetry.then(|| place(PanelId::Telemetry)),
        right: o.ascii.then(|| place(PanelId::Ascii)),
        center: place(PanelId::Clock),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn screen(w: f32, h: f32) -> Rect {
        Rect::from_min_size(Pos2::ZERO, vec2(w, h))
    }

    fn assert_inside(outer: Rect, inner: Rect) {
        assert!(
            outer.expand(0.01).contains_rect(inner),
            "{inner:?} not inside {outer:?}"
        );
    }

    #[test]
    fn everything_fits_inside_the_screen_for_common_resolutions() {
        for (w, h) in [
            (1280.0, 720.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
            (3840.0, 2160.0),
            (1366.0, 768.0),
            (800.0, 600.0),
        ] {
            let s = screen(w, h);
            let l = compute(s, true, true, true);
            for r in [Some(l.status), l.hints, l.left, l.right, Some(l.center)]
                .into_iter()
                .flatten()
            {
                assert_inside(s, r);
                assert!(r.width() >= 0.0 && r.height() >= 0.0);
            }
        }
    }

    #[test]
    fn columns_do_not_overlap_the_centre() {
        let l = compute(screen(1920.0, 1080.0), true, true, true);
        let (left, right) = (l.left.unwrap(), l.right.unwrap());
        assert!(left.max.x <= l.center.min.x);
        assert!(l.center.max.x <= right.min.x);
        assert!(
            l.center.width() > 700.0,
            "centre should keep most of the width"
        );
    }

    #[test]
    fn narrow_windows_drop_columns_ascii_first() {
        // The minimum window size drops both columns.
        let tiny = compute(screen(640.0, 400.0), true, true, true);
        assert!(tiny.left.is_none() && tiny.right.is_none());
        // 1024x768: room for telemetry but not for the ASCII column as well.
        let mid = compute(screen(1024.0, 768.0), true, true, true);
        assert!(mid.left.is_some() && mid.right.is_none());
        // 1280x720 and up show everything.
        let wide = compute(screen(1280.0, 720.0), true, true, true);
        assert!(wide.left.is_some() && wide.right.is_some());
    }

    #[test]
    fn centre_never_gets_narrower_than_the_minimum_when_columns_are_shown() {
        for (w, h) in [
            (1024.0, 768.0),
            (1280.0, 720.0),
            (1366.0, 768.0),
            (1920.0, 1080.0),
            (2560.0, 1440.0),
        ] {
            let l = compute(screen(w, h), true, true, true);
            if l.left.is_some() || l.right.is_some() {
                assert!(
                    l.center.width() >= MIN_CENTER_WIDTH * l.unit - 0.5,
                    "{w}x{h}: {}",
                    l.center.width()
                );
            }
        }
    }

    #[test]
    fn flags_hide_panels() {
        let l = compute(screen(1920.0, 1080.0), false, false, false);
        assert!(l.left.is_none() && l.right.is_none() && l.hints.is_none());
    }

    #[test]
    fn unit_is_clamped_and_total() {
        assert_eq!(unit_for(1080.0), 1.0);
        assert_eq!(unit_for(10.0), MIN_UNIT);
        assert_eq!(unit_for(100_000.0), 2.5);
        assert_eq!(unit_for(f32::NAN), 1.0);
    }

    #[test]
    fn custom_layout_places_panels_inside_the_band() {
        let s = screen(1920.0, 1080.0);
        let saved = LayoutConfig::default();
        let l = compute_custom(s, &Options::new(true, true, true), &saved);
        for r in [l.left.unwrap(), l.right.unwrap(), l.center] {
            assert_inside(l.band, r);
        }
        assert_inside(s, l.band);
        // Flags still hide panels; the clock stays.
        let l = compute_custom(s, &Options::new(false, false, false), &saved);
        assert!(l.left.is_none() && l.right.is_none() && l.hints.is_none());
        assert!(l.center.width() > 0.0);
    }

    #[test]
    fn normalize_and_denormalize_round_trip() {
        let band = Rect::from_min_size(Pos2::new(30.0, 60.0), vec2(1600.0, 800.0));
        let n = NormRect::new(0.2, 0.1, 0.5, 0.6);
        let back = normalize(band, denormalize(band, n));
        for (a, b) in [(n.x, back.x), (n.y, back.y), (n.w, back.w), (n.h, back.h)] {
            assert!((a - b).abs() < 1e-4, "{n:?} vs {back:?}");
        }
    }

    #[test]
    fn normalize_survives_degenerate_input() {
        let band = Rect::from_min_size(Pos2::ZERO, vec2(0.0, 0.0));
        let n = normalize(
            band,
            Rect::from_min_size(Pos2::new(f32::NAN, 5.0), vec2(1e9, -3.0)),
        );
        assert!(n.is_valid());
    }

    #[test]
    fn theme_scale_and_density_change_the_result_within_bounds() {
        let s = screen(1920.0, 1080.0);
        let base = compute_with(s, &Options::new(true, true, true));
        let big = compute_with(
            s,
            &Options {
                scale: 1.5,
                density: 1.6,
                ..Options::new(true, true, true)
            },
        );
        assert!(big.unit > base.unit);
        assert!(big.band.width() < base.band.width(), "denser margins");
        for hostile in [f32::NAN, f32::INFINITY, -4.0, 1e9] {
            let l = compute_with(
                s,
                &Options {
                    scale: hostile,
                    density: hostile,
                    ..Options::new(true, true, true)
                },
            );
            assert!((0.7..=3.5).contains(&l.unit), "{hostile}: {}", l.unit);
            assert!(l.band.width() >= 0.0 && l.band.height() >= 0.0);
        }
    }
}
