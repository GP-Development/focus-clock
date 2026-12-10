//! A phase-correct ASCII moon disc (M7). Pure and deterministic.

use crate::grid::Grid;

/// Largest side accepted, in cells (bounds the allocation whatever the caller passes).
pub const MAX_MOON_CELLS: usize = 80;

/// Renders the moon at lunar-cycle position `cycle` (`0` new, `0.25` first quarter, `0.5` full, `0.75` last quarter;
/// values outside `0..1` wrap, non-finite is treated as new moon) into a `width × height` grid.
///
/// Character cells are about twice as tall as wide, so a round disc needs `width ≈ 2 × height`. The lit side is on
/// the right while waxing and on the left while waning (northern-hemisphere view). Lit cells use bright glyphs with a
/// fixed pseudo-random "maria" texture; the unlit disc is a faint dotted earthshine outline.
#[must_use]
pub fn moon_disc(width: usize, height: usize, cycle: f64) -> Grid {
    let (w, h) = (width.min(MAX_MOON_CELLS), height.min(MAX_MOON_CELLS));
    let mut grid = Grid::new(w, h);
    if w == 0 || h == 0 {
        return grid;
    }
    let cycle = if cycle.is_finite() {
        cycle.rem_euclid(1.0)
    } else {
        0.0
    };
    let angle = std::f64::consts::TAU * cycle;
    let term = angle.cos();
    let waxing = cycle < 0.5;
    for y in 0..h {
        for x in 0..w {
            let nx = (x as f64 + 0.5) / w as f64 * 2.0 - 1.0;
            let ny = (y as f64 + 0.5) / h as f64 * 2.0 - 1.0;
            if nx * nx + ny * ny > 1.0 {
                continue;
            }
            let chord = (1.0 - ny * ny).sqrt();
            let lit = if waxing {
                nx >= term * chord
            } else {
                nx <= -term * chord
            };
            // Deterministic texture from the cell position (no RNG, no time).
            let n = (x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663)) % 11;
            if lit {
                let (ch, i) = match n {
                    0 | 1 => ('o', 0.55),
                    2 => ('.', 0.45),
                    3..=5 => ('%', 0.8),
                    _ => ('#', 1.0),
                };
                grid.set(x, y, ch, i);
            } else {
                grid.set(x, y, if (x + y) % 2 == 0 { '·' } else { ' ' }, 0.18);
            }
        }
    }
    grid
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lit(g: &Grid) -> usize {
        g.rows().flatten().filter(|c| c.intensity > 0.4).count()
    }

    fn lit_in_columns(g: &Grid, range: std::ops::Range<usize>) -> usize {
        g.rows()
            .flat_map(|r| r[range.clone()].iter())
            .filter(|c| c.intensity > 0.4)
            .count()
    }

    #[test]
    fn new_moon_has_nothing_lit_and_full_moon_is_a_round_disc() {
        let new = moon_disc(40, 20, 0.0);
        assert_eq!(lit(&new), 0);
        let full = moon_disc(40, 20, 0.5);
        assert!(lit(&full) > 400, "{}", lit(&full));
        // The corners stay empty: it is a disc, not a rectangle.
        assert_eq!(full.get(0, 0).unwrap().ch, ' ');
        assert_eq!(full.get(39, 19).unwrap().ch, ' ');
    }

    #[test]
    fn waxing_lights_the_right_and_waning_the_left() {
        let (waxing, waning) = (moon_disc(40, 20, 0.25), moon_disc(40, 20, 0.75));
        assert!(lit_in_columns(&waxing, 20..40) > 5 * lit_in_columns(&waxing, 0..20));
        assert!(lit_in_columns(&waning, 0..20) > 5 * lit_in_columns(&waning, 20..40));
    }

    #[test]
    fn lit_area_grows_towards_full() {
        let counts: Vec<usize> = [0.0, 0.1, 0.2, 0.3, 0.4, 0.5]
            .iter()
            .map(|c| lit(&moon_disc(40, 20, *c)))
            .collect();
        assert!(counts.windows(2).all(|w| w[0] <= w[1]), "{counts:?}");
    }

    #[test]
    fn hostile_inputs_are_safe() {
        assert_eq!(moon_disc(0, 5, 0.5).rows().count(), 0);
        let big = moon_disc(100_000, 100_000, f64::NAN);
        assert_eq!(
            (big.width(), big.height()),
            (MAX_MOON_CELLS, MAX_MOON_CELLS)
        );
        assert_eq!(lit(&big), 0, "NaN is treated as a new moon");
        let _ = moon_disc(10, 5, -3.7);
        let _ = moon_disc(10, 5, f64::INFINITY);
    }
}
