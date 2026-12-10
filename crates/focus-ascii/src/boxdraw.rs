//! Unicode box drawing and bar helpers.

use crate::grid::Grid;

/// Line style for [`draw_box`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BoxStyle {
    /// `┌─┐│└┘`
    Light,
    /// `┏━┓┃┗┛`
    Heavy,
    /// `╔═╗║╚╝`
    Double,
    /// `╭─╮│╰╯`
    Rounded,
}

/// The characters of a [`BoxStyle`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BoxChars {
    /// Top-left corner.
    pub top_left: char,
    /// Top-right corner.
    pub top_right: char,
    /// Bottom-left corner.
    pub bottom_left: char,
    /// Bottom-right corner.
    pub bottom_right: char,
    /// Horizontal edge.
    pub horizontal: char,
    /// Vertical edge.
    pub vertical: char,
    /// Left T-junction (`├`).
    pub tee_left: char,
    /// Right T-junction (`┤`).
    pub tee_right: char,
}

impl BoxStyle {
    /// The characters for this style.
    #[must_use]
    pub const fn chars(self) -> BoxChars {
        match self {
            Self::Light => BoxChars {
                top_left: '┌',
                top_right: '┐',
                bottom_left: '└',
                bottom_right: '┘',
                horizontal: '─',
                vertical: '│',
                tee_left: '├',
                tee_right: '┤',
            },
            Self::Heavy => BoxChars {
                top_left: '┏',
                top_right: '┓',
                bottom_left: '┗',
                bottom_right: '┛',
                horizontal: '━',
                vertical: '┃',
                tee_left: '┣',
                tee_right: '┫',
            },
            Self::Double => BoxChars {
                top_left: '╔',
                top_right: '╗',
                bottom_left: '╚',
                bottom_right: '╝',
                horizontal: '═',
                vertical: '║',
                tee_left: '╠',
                tee_right: '╣',
            },
            Self::Rounded => BoxChars {
                top_left: '╭',
                top_right: '╮',
                bottom_left: '╰',
                bottom_right: '╯',
                horizontal: '─',
                vertical: '│',
                tee_left: '├',
                tee_right: '┤',
            },
        }
    }
}

/// Draws a rectangle outline of `w × h` cells with its top-left at `(x, y)`.
/// Boxes smaller than 2×2 are ignored; anything outside the grid is clipped.
pub fn draw_box(
    grid: &mut Grid,
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    style: BoxStyle,
    intensity: f32,
) {
    if w < 2 || h < 2 {
        return;
    }
    let c = style.chars();
    let (right, bottom) = (x + w - 1, y + h - 1);
    for dx in 1..w - 1 {
        grid.set(x + dx, y, c.horizontal, intensity);
        grid.set(x + dx, bottom, c.horizontal, intensity);
    }
    for dy in 1..h - 1 {
        grid.set(x, y + dy, c.vertical, intensity);
        grid.set(right, y + dy, c.vertical, intensity);
    }
    grid.set(x, y, c.top_left, intensity);
    grid.set(right, y, c.top_right, intensity);
    grid.set(x, bottom, c.bottom_left, intensity);
    grid.set(right, bottom, c.bottom_right, intensity);
}

/// Left-aligned partial blocks for 1/8 … 7/8 of a cell.
const EIGHTHS: [char; 7] = ['▏', '▎', '▍', '▌', '▋', '▊', '▉'];

/// Track character for the unfilled part of a bar.
pub const TRACK: char = '░';

/// A progress bar split into its filled and unfilled parts so the UI can colour them differently.
/// `filled` includes the partial-block cell (if any); together the parts are exactly `width` characters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Bar {
    /// Solid blocks plus an optional eighth-block partial.
    pub filled: String,
    /// Track characters for the remainder.
    pub track: String,
}

impl Bar {
    /// The full bar as one string.
    #[must_use]
    pub fn to_text(&self) -> String {
        format!("{}{}", self.filled, self.track)
    }
}

/// Builds a progress bar `width` characters wide with 1/8-cell resolution.
/// `fraction` is clamped to `0..=1`; NaN counts as 0.
#[must_use]
pub fn progress_bar(fraction: f64, width: usize) -> Bar {
    let f = if fraction.is_nan() {
        0.0
    } else {
        fraction.clamp(0.0, 1.0)
    };
    let total_eighths = (f * width as f64 * 8.0).round() as usize;
    let full = (total_eighths / 8).min(width);
    let rem = if full >= width { 0 } else { total_eighths % 8 };

    let mut filled = "█".repeat(full);
    let mut used = full;
    if rem > 0 {
        filled.push(EIGHTHS[rem - 1]);
        used += 1;
    }
    Bar {
        filled,
        track: TRACK.to_string().repeat(width - used),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bar_is_always_exactly_width_chars() {
        for width in [0, 1, 7, 40] {
            for f in [
                -1.0,
                0.0,
                0.013,
                0.5,
                0.999,
                1.0,
                2.0,
                f64::NAN,
                f64::INFINITY,
            ] {
                let bar = progress_bar(f, width);
                assert_eq!(bar.to_text().chars().count(), width, "f={f} width={width}");
            }
        }
    }

    #[test]
    fn bar_extremes() {
        assert_eq!(progress_bar(0.0, 4).to_text(), "░░░░");
        assert_eq!(progress_bar(1.0, 4).to_text(), "████");
        assert_eq!(progress_bar(0.5, 4).to_text(), "██░░");
    }

    #[test]
    fn bar_uses_partial_blocks() {
        // 10 cells * 0.25 = 2.5 cells → two full + a half block.
        assert_eq!(progress_bar(0.25, 10).to_text(), "██▌░░░░░░░");
    }

    #[test]
    fn bar_is_monotonic() {
        let mut last = 0;
        for i in 0..=1000 {
            let bar = progress_bar(f64::from(i) / 1000.0, 33);
            let weight = bar.filled.chars().count() * 8
                - bar
                    .filled
                    .chars()
                    .last()
                    .and_then(|c| EIGHTHS.iter().position(|e| *e == c).map(|p| 7 - p))
                    .unwrap_or(0);
            assert!(weight >= last);
            last = weight;
        }
    }

    #[test]
    fn draw_box_draws_corners_and_clips() {
        let mut g = Grid::new(5, 3);
        draw_box(&mut g, 0, 0, 5, 3, BoxStyle::Double, 1.0);
        assert_eq!(g.get(0, 0).unwrap().ch, '╔');
        assert_eq!(g.get(4, 0).unwrap().ch, '╗');
        assert_eq!(g.get(0, 2).unwrap().ch, '╚');
        assert_eq!(g.get(4, 2).unwrap().ch, '╝');
        assert_eq!(g.get(2, 0).unwrap().ch, '═');
        assert_eq!(g.get(0, 1).unwrap().ch, '║');
        // Oversized box must not panic.
        draw_box(&mut g, 3, 1, 50, 50, BoxStyle::Light, 1.0);
        // Degenerate boxes are ignored.
        draw_box(&mut g, 0, 0, 1, 1, BoxStyle::Light, 1.0);
    }
}
