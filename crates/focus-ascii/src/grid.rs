//! Character-cell grids: the data the ASCII engine produces and the UI paints.

/// One character cell.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Cell {
    /// The glyph to draw.
    pub ch: char,
    /// Brightness in `0.0..=1.0`; the UI maps it to a colour between the theme's dim and bright tones.
    pub intensity: f32,
}

impl Cell {
    /// An empty (space, zero-intensity) cell.
    pub const BLANK: Self = Self {
        ch: ' ',
        intensity: 0.0,
    };
}

/// A row-major grid of [`Cell`]s.
#[derive(Debug, Clone, PartialEq)]
pub struct Grid {
    width: usize,
    height: usize,
    cells: Vec<Cell>,
}

impl Grid {
    /// Creates a blank grid. Either dimension may be zero (an empty grid).
    #[must_use]
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            cells: vec![Cell::BLANK; width.saturating_mul(height)],
        }
    }

    /// Width in cells.
    #[must_use]
    pub fn width(&self) -> usize {
        self.width
    }

    /// Height in cells.
    #[must_use]
    pub fn height(&self) -> usize {
        self.height
    }

    /// The cell at `(x, y)`, or `None` if out of bounds.
    #[must_use]
    pub fn get(&self, x: usize, y: usize) -> Option<Cell> {
        (x < self.width && y < self.height).then(|| self.cells[y * self.width + x])
    }

    /// Sets the cell at `(x, y)`; out-of-bounds writes are ignored (clipping). Intensity is clamped to `0..=1`.
    pub fn set(&mut self, x: usize, y: usize, ch: char, intensity: f32) {
        if x < self.width && y < self.height {
            self.cells[y * self.width + x] = Cell {
                ch,
                intensity: if intensity.is_nan() {
                    0.0
                } else {
                    intensity.clamp(0.0, 1.0)
                },
            };
        }
    }

    /// Iterates rows top to bottom as slices of cells.
    pub fn rows(&self) -> impl Iterator<Item = &[Cell]> {
        // `chunks` panics on 0; guard so an empty grid yields no rows instead.
        self.cells.chunks(self.width.max(1)).take(self.height)
    }

    /// Writes `text` starting at `(x, y)`, clipped to the grid.
    pub fn put_str(&mut self, x: usize, y: usize, text: &str, intensity: f32) {
        for (i, ch) in text.chars().enumerate() {
            self.set(x + i, y, ch, intensity);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_grid_is_blank_and_sized() {
        let g = Grid::new(4, 3);
        assert_eq!((g.width(), g.height()), (4, 3));
        assert_eq!(g.rows().count(), 3);
        assert!(
            g.rows()
                .all(|r| r.len() == 4 && r.iter().all(|c| *c == Cell::BLANK))
        );
    }

    #[test]
    fn empty_grids_do_not_panic() {
        for (w, h) in [(0, 0), (0, 5), (5, 0)] {
            let g = Grid::new(w, h);
            assert_eq!(g.rows().count(), 0);
            assert!(g.get(0, 0).is_none());
        }
    }

    #[test]
    fn set_clips_and_clamps() {
        let mut g = Grid::new(2, 2);
        g.set(5, 5, 'x', 1.0); // ignored
        g.set(1, 1, 'y', 7.0);
        g.set(0, 0, 'n', f32::NAN);
        assert_eq!(g.get(1, 1).unwrap().intensity, 1.0);
        assert_eq!(g.get(0, 0).unwrap().intensity, 0.0);
        assert_eq!(g.get(1, 0), Some(Cell::BLANK));
    }

    #[test]
    fn put_str_clips_at_the_edge() {
        let mut g = Grid::new(3, 1);
        g.put_str(1, 0, "abcd", 0.5);
        assert_eq!(g.get(0, 0).unwrap().ch, ' ');
        assert_eq!(g.get(1, 0).unwrap().ch, 'a');
        assert_eq!(g.get(2, 0).unwrap().ch, 'b');
    }
}
