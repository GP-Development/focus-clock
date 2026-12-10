//! Responsive dashboard layout as a pure function of screen size and visibility flags.
//!
//! Units: egui points. `unit = height / 1080` (clamped) scales everything so the design reads the same from a
//! 720p window to a 4K fullscreen display. This is the fixed Milestone-1 layout; the configurable layout engine
//! (saved/resizable panels) will replace it (roadmap M5).

use egui::{Pos2, Rect, vec2};

/// Computed rectangles for one frame.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Layout {
    /// UI scale factor.
    pub unit: f32,
    /// Top status bar.
    pub status: Rect,
    /// Bottom key-hint bar, if visible.
    pub hints: Option<Rect>,
    /// Left (telemetry) column, if visible.
    pub left: Option<Rect>,
    /// Right (ASCII) column, if visible.
    pub right: Option<Rect>,
    /// Central clock area.
    pub center: Rect,
}

/// Side columns are dropped (telemetry first kept, ASCII dropped first) when the centre would get narrower than this
/// many design points; the clock must stay legible.
const MIN_CENTER_WIDTH: f32 = 700.0;
/// Smallest UI scale: below this the smallest labels (11 pt × unit) stop being legible.
const MIN_UNIT: f32 = 0.85;

/// UI scale for a screen of the given height.
#[must_use]
pub fn unit_for(height: f32) -> f32 {
    if height.is_finite() {
        (height / 1080.0).clamp(MIN_UNIT, 2.5)
    } else {
        1.0
    }
}

/// Computes the layout. Columns that do not fit are hidden regardless of their flag.
#[must_use]
pub fn compute(screen: Rect, telemetry: bool, ascii: bool, hints: bool) -> Layout {
    let unit = unit_for(screen.height());
    let margin = 18.0 * unit;
    let bar_h = 30.0 * unit;
    let gap = 14.0 * unit;

    let inner = screen.shrink(margin);
    let status = Rect::from_min_size(inner.min, vec2(inner.width(), bar_h));
    let hints_rect = hints.then(|| {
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

    let left_w = 330.0 * unit;
    let right_w = 380.0 * unit;
    let min_center = MIN_CENTER_WIDTH * unit;
    // Greedy: keep the telemetry column if the centre stays wide enough, then the ASCII column likewise.
    let mut remaining = band.width();
    let show_left = telemetry && remaining - left_w - gap >= min_center;
    if show_left {
        remaining -= left_w + gap;
    }
    let show_right = ascii && remaining - right_w - gap >= min_center;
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
        hints: hints_rect,
        left,
        right,
        center,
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
}
