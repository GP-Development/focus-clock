//! Right column: the CHRONOS wordmark and the animated ASCII orbit scene.

use std::f32::consts::{FRAC_PI_2, TAU};

use egui::{Align2, Painter, Pos2, Rect, vec2};
use focus_ascii::banner::chronos_lines;
use focus_ascii::{OrbitParams, OrbitScene};

use crate::style::{UiColors, mono};
use crate::widgets::ascii_view::{cell_size, paint_grid};
use crate::widgets::frame::draw_panel;

/// Upper bounds so a huge window cannot make the CPU scene expensive.
const MAX_COLS: usize = 110;
const MAX_ROWS: usize = 70;

/// Inputs for [`draw`].
#[derive(Debug)]
pub struct AsciiView<'a> {
    /// Scene generator.
    pub scene: &'a OrbitScene,
    /// Animation time in seconds.
    pub time_s: f32,
    /// Fraction of the local day elapsed (0..1) — steers the sun direction.
    pub day_fraction: f64,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

/// Paints the ASCII panel into `rect`.
pub fn draw(painter: &Painter, rect: Rect, v: &AsciiView<'_>) {
    let (c, u) = (v.colors, v.unit);
    let inner = draw_panel(painter, rect, "ORBITAL VIEW", c, u);

    // Wordmark.
    let banner_font = mono(15.0 * u);
    let banner_cell = cell_size(painter, &banner_font);
    let lines = chronos_lines();
    let mut y = inner.min.y;
    for line in &lines {
        let w = line.chars().count() as f32 * banner_cell.x;
        painter.text(
            Pos2::new(inner.center().x - w * 0.5, y),
            Align2::LEFT_TOP,
            line,
            banner_font.clone(),
            c.accent,
        );
        y += banner_cell.y;
    }
    y += 6.0 * u;
    painter.text(
        Pos2::new(inner.center().x, y),
        Align2::CENTER_TOP,
        "SYNTHETIC ORBIT · NOT TO SCALE",
        mono(10.0 * u),
        c.secondary,
    );
    y += 22.0 * u;

    // Scene fills the remaining area.
    let font = mono(12.0 * u);
    let cell = cell_size(painter, &font);
    let area = Rect::from_min_max(Pos2::new(inner.min.x, y), inner.max);
    if area.width() < cell.x * 6.0 || area.height() < cell.y * 4.0 {
        return;
    }
    let cols = ((area.width() / cell.x).floor() as usize).clamp(1, MAX_COLS);
    let rows = ((area.height() / cell.y).floor() as usize).clamp(1, MAX_ROWS);
    // Sun from the east at 06:00, overhead at noon, from the west at 18:00, behind the planet at midnight.
    let sun_angle = (v.day_fraction as f32 - 0.25) * TAU;
    let params = OrbitParams {
        sun_angle: if sun_angle.is_finite() {
            sun_angle
        } else {
            FRAC_PI_2
        },
        cell_aspect: cell.x / cell.y,
        ..OrbitParams::default()
    };
    let grid = v.scene.render(&params, cols, rows, v.time_s);
    let size = vec2(cols as f32 * cell.x, rows as f32 * cell.y);
    let origin = Pos2::new(
        area.center().x - size.x * 0.5,
        area.min.y + (area.height() - size.y) * 0.5,
    );
    paint_grid(
        painter,
        origin,
        &grid,
        &font,
        cell,
        UiColors::fade(c.grid, 1.0),
        c.ascii_tint,
    );
}
