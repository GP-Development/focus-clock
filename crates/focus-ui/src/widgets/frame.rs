//! Terminal-style panel chrome: translucent surface, hairline border, corner brackets, and a title header.

use egui::{Align2, Color32, Painter, Pos2, Rect, Stroke, StrokeKind, vec2};
use focus_config::BorderKind;

use crate::style::{UiColors, bold};

/// Paints the panel and returns the inner content rectangle (below the header, inside the padding).
pub fn draw_panel(
    painter: &Painter,
    rect: Rect,
    title: &str,
    colors: &UiColors,
    unit: f32,
) -> Rect {
    let look = colors.look;
    let radius = if look.border == BorderKind::Rounded {
        6.0 * unit
    } else {
        0.0
    };
    let line = Stroke::new((look.border_width * unit).max(0.75), colors.grid);
    painter.rect_filled(rect, radius, UiColors::fade(colors.surface, 0.72));
    painter.rect_stroke(rect, radius, line, StrokeKind::Inside);
    if look.border == BorderKind::Double {
        let inner = rect.shrink((4.0 * unit).max(3.0));
        painter.rect_stroke(inner, 0.0, line, StrokeKind::Inside);
    }
    if look.brackets {
        corner_brackets(painter, rect, colors.accent, unit);
    }

    let pad = 14.0 * unit * look.density;
    let header_h = 26.0 * unit;
    painter.text(
        Pos2::new(rect.min.x + pad, rect.min.y + header_h * 0.5 + 2.0 * unit),
        Align2::LEFT_CENTER,
        format!("▌{title}"),
        bold(12.0 * unit),
        colors.accent,
    );
    let y = rect.min.y + header_h + 4.0 * unit;
    painter.line_segment(
        [
            Pos2::new(rect.min.x + pad, y),
            Pos2::new(rect.max.x - pad, y),
        ],
        Stroke::new(1.0, UiColors::fade(colors.grid, 0.9)),
    );
    Rect::from_min_max(
        Pos2::new(rect.min.x + pad, y + 10.0 * unit),
        Pos2::new(rect.max.x - pad, rect.max.y - pad),
    )
}

/// Short L-shaped brackets at the four corners.
pub fn corner_brackets(painter: &Painter, rect: Rect, color: Color32, unit: f32) {
    let len = 12.0 * unit;
    let stroke = Stroke::new(1.5, color);
    let r = rect.expand(0.5);
    for (corner, dx, dy) in [
        (r.left_top(), 1.0, 1.0),
        (r.right_top(), -1.0, 1.0),
        (r.left_bottom(), 1.0, -1.0),
        (r.right_bottom(), -1.0, -1.0),
    ] {
        painter.line_segment([corner, corner + vec2(len * dx, 0.0)], stroke);
        painter.line_segment([corner, corner + vec2(0.0, len * dy)], stroke);
    }
}
