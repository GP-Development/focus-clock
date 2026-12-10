//! Seven-segment numerals drawn as polygons: bright lit segments with a cheap glow, dim "ghost" segments for the unlit ones.
//!
//! This is the CPU-side glow approximation (RENDERING.md §6); true bloom is planned for the post-processing milestone.

use egui::{Color32, Painter, Pos2, Shape, Stroke, vec2};

/// Width of a digit relative to its height.
pub const DIGIT_ASPECT: f32 = 0.56;
/// Width of a colon cell relative to digit height.
pub const COLON_ASPECT: f32 = 0.24;
/// Spacing between glyphs relative to digit height.
pub const GAP_ASPECT: f32 = 0.14;
/// Horizontal shear giving the numerals a slight italic lean (positive leans right).
const SKEW: f32 = 0.09;

// Segment bits: a=top, b=top-right, c=bottom-right, d=bottom, e=bottom-left, f=top-left, g=middle.
const A: u8 = 1;
const B: u8 = 2;
const C: u8 = 4;
const D: u8 = 8;
const E: u8 = 16;
const F: u8 = 32;
const G: u8 = 64;

const DIGITS: [u8; 10] = [
    A | B | C | D | E | F,     // 0
    B | C,                     // 1
    A | B | G | E | D,         // 2
    A | B | G | C | D,         // 3
    F | G | B | C,             // 4
    A | F | G | C | D,         // 5
    A | F | G | E | C | D,     // 6
    A | B | C,                 // 7
    A | B | C | D | E | F | G, // 8
    A | B | C | D | F | G,     // 9
];

/// Segment bitmask for a digit `0..=9` (`None` for anything else).
#[must_use]
pub fn mask_for(digit: u8) -> Option<u8> {
    DIGITS.get(usize::from(digit)).copied()
}

/// Colours for one numeral run.
#[derive(Debug, Clone, Copy)]
pub struct SegStyle {
    /// Lit segment fill.
    pub lit: Color32,
    /// Glow tint around lit segments.
    pub glow: Color32,
    /// Unlit ("ghost") segment fill.
    pub ghost: Color32,
    /// Draw the glow halo.
    pub glow_enabled: bool,
}

/// Width of a run of glyphs (`0-9` and `:`) at digit height `h`, including inter-glyph gaps.
#[must_use]
pub fn run_width(text: &str, h: f32) -> f32 {
    let mut w = 0.0;
    let mut n = 0;
    for ch in text.chars() {
        w += if ch == ':' || ch == '.' {
            COLON_ASPECT * h
        } else {
            DIGIT_ASPECT * h
        };
        n += 1;
    }
    if n > 1 {
        w += GAP_ASPECT * h * (n - 1) as f32;
    }
    w
}

/// Draws a run of glyphs with its top-left at `origin`; returns the width consumed.
/// `colon_brightness` (`0..=1`) scales the colon/dot alpha so callers can pulse them.
pub fn draw_run(
    painter: &Painter,
    origin: Pos2,
    h: f32,
    text: &str,
    colon_brightness: f32,
    style: &SegStyle,
) -> f32 {
    let mut x = origin.x;
    for ch in text.chars() {
        let pos = Pos2::new(x, origin.y);
        match ch {
            ':' => {
                draw_colon(painter, pos, h, colon_brightness, style);
                x += COLON_ASPECT * h + GAP_ASPECT * h;
            }
            '.' => {
                draw_dot(painter, pos, h, colon_brightness, style);
                x += COLON_ASPECT * h + GAP_ASPECT * h;
            }
            c => {
                let digit = c.to_digit(10).and_then(|d| u8::try_from(d).ok());
                draw_digit(painter, pos, h, digit, style);
                x += DIGIT_ASPECT * h + GAP_ASPECT * h;
            }
        }
    }
    run_width(text, h)
}

fn thickness(h: f32) -> f32 {
    h * 0.105
}

/// Applies the italic shear about the digit's vertical centre.
fn skew(p: Pos2, y_mid: f32) -> Pos2 {
    Pos2::new(p.x + (y_mid - p.y) * SKEW, p.y)
}

fn horizontal(xa: f32, xb: f32, yc: f32, t: f32, y_mid: f32) -> Vec<Pos2> {
    let h2 = t * 0.5;
    [
        (xa, yc),
        (xa + h2, yc - h2),
        (xb - h2, yc - h2),
        (xb, yc),
        (xb - h2, yc + h2),
        (xa + h2, yc + h2),
    ]
    .into_iter()
    .map(|(x, y)| skew(Pos2::new(x, y), y_mid))
    .collect()
}

fn vertical(xc: f32, ya: f32, yb: f32, t: f32, y_mid: f32) -> Vec<Pos2> {
    let h2 = t * 0.5;
    [
        (xc, ya),
        (xc + h2, ya + h2),
        (xc + h2, yb - h2),
        (xc, yb),
        (xc - h2, yb - h2),
        (xc - h2, ya + h2),
    ]
    .into_iter()
    .map(|(x, y)| skew(Pos2::new(x, y), y_mid))
    .collect()
}

/// Polygon for segment bit index `0..7` (a, b, c, d, e, f, g) of a digit whose top-left is `origin`.
fn segment_polygon(seg: usize, origin: Pos2, h: f32) -> Vec<Pos2> {
    let w = DIGIT_ASPECT * h;
    let t = thickness(h);
    let gap = t * 0.2;
    let (xl, xr) = (origin.x + t * 0.5, origin.x + w - t * 0.5);
    let (yt, ym, yb) = (
        origin.y + t * 0.5,
        origin.y + h * 0.5,
        origin.y + h - t * 0.5,
    );
    let mid = ym;
    match seg {
        0 => horizontal(xl + gap, xr - gap, yt, t, mid), // a
        1 => vertical(xr, yt + gap, ym - gap, t, mid),   // b
        2 => vertical(xr, ym + gap, yb - gap, t, mid),   // c
        3 => horizontal(xl + gap, xr - gap, yb, t, mid), // d
        4 => vertical(xl, ym + gap, yb - gap, t, mid),   // e
        5 => vertical(xl, yt + gap, ym - gap, t, mid),   // f
        _ => horizontal(xl + gap, xr - gap, ym, t, mid), // g
    }
}

/// Draws one digit (`None` draws only ghost segments).
pub fn draw_digit(painter: &Painter, origin: Pos2, h: f32, digit: Option<u8>, style: &SegStyle) {
    let mask = digit.and_then(mask_for).unwrap_or(0);
    let t = thickness(h);
    // Ghosts first so lit segments and their glow draw on top.
    for seg in 0..7 {
        if mask & (1 << seg) == 0 {
            painter.add(Shape::convex_polygon(
                segment_polygon(seg, origin, h),
                style.ghost,
                Stroke::NONE,
            ));
        }
    }
    for seg in 0..7 {
        if mask & (1 << seg) != 0 {
            let pts = segment_polygon(seg, origin, h);
            if style.glow_enabled {
                painter.add(Shape::convex_polygon(
                    pts.clone(),
                    Color32::TRANSPARENT,
                    Stroke::new(t * 0.9, style.glow.gamma_multiply(0.045)),
                ));
                painter.add(Shape::convex_polygon(
                    pts.clone(),
                    Color32::TRANSPARENT,
                    Stroke::new(t * 0.45, style.glow.gamma_multiply(0.09)),
                ));
            }
            painter.add(Shape::convex_polygon(pts, style.lit, Stroke::NONE));
        }
    }
}

fn dot_positions(origin: Pos2, h: f32) -> [Pos2; 2] {
    let y_mid = origin.y + h * 0.5;
    let cx = origin.x + COLON_ASPECT * h * 0.5;
    [
        skew(Pos2::new(cx, origin.y + h * 0.32), y_mid),
        skew(Pos2::new(cx, origin.y + h * 0.68), y_mid),
    ]
}

fn draw_square(painter: &Painter, centre: Pos2, side: f32, brightness: f32, style: &SegStyle) {
    let rect = egui::Rect::from_center_size(centre, vec2(side, side));
    if style.glow_enabled {
        painter.rect_filled(
            rect.expand(side * 0.5),
            0.0,
            style.glow.gamma_multiply(0.07 * brightness),
        );
    }
    painter.rect_filled(
        rect,
        0.0,
        style.lit.gamma_multiply(brightness.clamp(0.0, 1.0)),
    );
}

/// Draws a colon (two squares).
pub fn draw_colon(painter: &Painter, origin: Pos2, h: f32, brightness: f32, style: &SegStyle) {
    let side = thickness(h) * 0.95;
    for c in dot_positions(origin, h) {
        draw_square(painter, c, side, brightness, style);
    }
}

/// Draws a single decimal point at the baseline.
pub fn draw_dot(painter: &Painter, origin: Pos2, h: f32, brightness: f32, style: &SegStyle) {
    let side = thickness(h) * 0.95;
    let y_mid = origin.y + h * 0.5;
    let c = skew(
        Pos2::new(origin.x + COLON_ASPECT * h * 0.5, origin.y + h - side * 0.5),
        y_mid,
    );
    draw_square(painter, c, side, brightness, style);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn digit_masks_match_the_classic_font() {
        assert_eq!(mask_for(8), Some(127));
        assert_eq!(mask_for(1).map(u8::count_ones), Some(2));
        assert_eq!(mask_for(7).map(u8::count_ones), Some(3));
        assert_eq!(
            mask_for(0).map(|m| m & G),
            Some(0),
            "zero has no middle bar"
        );
        assert_eq!(mask_for(10), None);
        // Segment counts for 0-9 are 6,2,5,5,4,5,6,3,7,6.
        let counts: Vec<u32> = (0..10).map(|d| mask_for(d).unwrap().count_ones()).collect();
        assert_eq!(counts, [6, 2, 5, 5, 4, 5, 6, 3, 7, 6]);
    }

    #[test]
    fn run_width_accounts_for_gaps() {
        let h = 100.0;
        assert_eq!(run_width("", h), 0.0);
        assert!((run_width("8", h) - DIGIT_ASPECT * h).abs() < 1e-4);
        let two = run_width("88", h);
        assert!((two - (2.0 * DIGIT_ASPECT + GAP_ASPECT) * h).abs() < 1e-3);
        let hm = run_width("12:34", h);
        assert!((hm - (4.0 * DIGIT_ASPECT + COLON_ASPECT + 4.0 * GAP_ASPECT) * h).abs() < 1e-3);
    }

    #[test]
    fn segment_polygons_stay_near_the_digit_box() {
        let origin = Pos2::new(10.0, 20.0);
        let h = 200.0;
        let w = DIGIT_ASPECT * h;
        for seg in 0..7 {
            let pts = segment_polygon(seg, origin, h);
            assert_eq!(pts.len(), 6);
            for p in pts {
                // Skew can push points sideways by at most h/2 * SKEW.
                let slack = h * 0.5 * SKEW + 1.0;
                assert!(
                    p.x >= origin.x - slack && p.x <= origin.x + w + slack,
                    "seg {seg} x={}",
                    p.x
                );
                assert!(
                    p.y >= origin.y - 1.0 && p.y <= origin.y + h + 1.0,
                    "seg {seg} y={}",
                    p.y
                );
            }
        }
    }
}
