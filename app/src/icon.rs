//! Procedurally generated window icon (a phosphor-green clock face), so no binary asset is needed.

use egui::IconData;

fn smooth(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Distance from point `p` to the segment `a`–`b`.
fn dist_to_segment(p: (f32, f32), a: (f32, f32), b: (f32, f32)) -> f32 {
    let (abx, aby) = (b.0 - a.0, b.1 - a.1);
    let len2 = abx * abx + aby * aby;
    let t = if len2 > 0.0 {
        (((p.0 - a.0) * abx + (p.1 - a.1) * aby) / len2).clamp(0.0, 1.0)
    } else {
        0.0
    };
    let (cx, cy) = (a.0 + abx * t, a.1 + aby * t);
    ((p.0 - cx).powi(2) + (p.1 - cy).powi(2)).sqrt()
}

/// Renders a `size × size` RGBA icon.
#[must_use]
pub fn icon_data(size: u32) -> IconData {
    let bg = (0x10_u8, 0x1B_u8, 0x19_u8);
    let fg = (0xA7_u8, 0xD6_u8, 0xA0_u8);
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    let px = 1.5 / size as f32;
    for y in 0..size {
        for x in 0..size {
            let p = (
                (x as f32 + 0.5) / size as f32 * 2.0 - 1.0,
                (y as f32 + 0.5) / size as f32 * 2.0 - 1.0,
            );
            let r = (p.0 * p.0 + p.1 * p.1).sqrt();
            let disc = 1.0 - smooth(0.92 - px, 0.92 + px, r);
            let ring = smooth(0.70 - px, 0.70, r) * (1.0 - smooth(0.80, 0.80 + px, r));
            let hour = 1.0
                - smooth(
                    0.06,
                    0.06 + px,
                    dist_to_segment(p, (0.0, 0.0), (0.0, -0.42)),
                );
            let minute = 1.0
                - smooth(
                    0.05,
                    0.05 + px,
                    dist_to_segment(p, (0.0, 0.0), (0.46, 0.12)),
                );
            let ink = ring.max(hour).max(minute).clamp(0.0, 1.0);
            let mix =
                |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * ink).round() as u8;
            rgba.extend_from_slice(&[
                mix(bg.0, fg.0),
                mix(bg.1, fg.1),
                mix(bg.2, fg.2),
                (disc * 255.0).round() as u8,
            ]);
        }
    }
    IconData {
        rgba,
        width: size,
        height: size,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_correct_size_and_is_round() {
        let icon = icon_data(64);
        assert_eq!((icon.width, icon.height), (64, 64));
        assert_eq!(icon.rgba.len(), 64 * 64 * 4);
        let alpha = |x: usize, y: usize| icon.rgba[(y * 64 + x) * 4 + 3];
        assert_eq!(alpha(0, 0), 0, "corners are transparent");
        assert_eq!(alpha(32, 32), 255, "centre is opaque");
    }
}
