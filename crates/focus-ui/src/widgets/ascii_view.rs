//! Paints a [`focus_ascii::Grid`] with the bundled monospace font.
//!
//! Each row becomes one `LayoutJob`; runs of equal brightness level are coalesced into one section so a typical
//! 40×20 panel costs a few hundred text sections per frame, not 800 galleys.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Color32, FontId, Painter, Pos2, Vec2};
use focus_ascii::Grid;

use crate::style::UiColors;

/// Number of brightness levels between the dim and bright colours.
const LEVELS: usize = 8;

/// Size in points of one character cell for `font`.
#[must_use]
pub fn cell_size(painter: &Painter, font: &FontId) -> Vec2 {
    painter.fonts_mut(|f| Vec2::new(f.glyph_width(font, 'M'), f.row_height(font)))
}

fn level_color(level: usize, dim: Color32, bright: Color32) -> Color32 {
    UiColors::mix(dim, bright, level as f32 / (LEVELS - 1) as f32)
}

/// Paints `grid` with its top-left at `origin`. `cell` must come from [`cell_size`] for the same font.
pub fn paint_grid(
    painter: &Painter,
    origin: Pos2,
    grid: &Grid,
    font: &FontId,
    cell: Vec2,
    dim: Color32,
    bright: Color32,
) {
    for (row_index, row) in grid.rows().enumerate() {
        let mut job = LayoutJob::default();
        job.wrap.max_width = f32::INFINITY;
        let mut run = String::new();
        let mut run_level: Option<usize> = None;

        let flush = |job: &mut LayoutJob, run: &mut String, level: Option<usize>| {
            if let (false, Some(level)) = (run.is_empty(), level) {
                job.append(
                    run,
                    0.0,
                    TextFormat {
                        font_id: font.clone(),
                        color: level_color(level, dim, bright),
                        valign: Align::TOP,
                        ..Default::default()
                    },
                );
            }
            run.clear();
        };

        for c in row {
            let level = (c.intensity * (LEVELS - 1) as f32).round() as usize;
            if run_level != Some(level) {
                flush(&mut job, &mut run, run_level);
                run_level = Some(level);
            }
            run.push(c.ch);
        }
        flush(&mut job, &mut run, run_level);

        if !job.sections.is_empty() {
            let galley = painter.layout_job(job);
            painter.galley(
                Pos2::new(origin.x, origin.y + row_index as f32 * cell.y),
                galley,
                Color32::WHITE,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn level_colours_interpolate_between_dim_and_bright() {
        let dim = Color32::from_rgb(0, 0, 0);
        let bright = Color32::from_rgb(255, 255, 255);
        assert_eq!(level_color(0, dim, bright), dim);
        assert_eq!(level_color(LEVELS - 1, dim, bright), bright);
    }
}
