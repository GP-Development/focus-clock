//! Which layers are visible at which scale, and the exposure model for star sprites.

use crate::cloud::LayerId;

/// What the camera is doing, as far as layer visibility cares.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ViewScale {
    /// First-person sky view with a vertical field of view in degrees.
    Sky {
        /// Vertical field of view, degrees.
        fov_deg: f64,
    },
    /// Orbit camera at a distance from its target, parsecs.
    Orbit {
        /// Distance, parsecs.
        dist_pc: f64,
    },
}

fn smooth(x: f64, a: f64, b: f64) -> f64 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Opacity `0..=1` of a layer (cross-fades between rungs of the zoom ladder).
#[must_use]
pub fn layer_alpha(id: LayerId, v: ViewScale) -> f32 {
    let a = match v {
        ViewScale::Sky { .. } => match id {
            LayerId::Stars => 1.0,
            LayerId::MilkyWay => 0.55,
            _ => 0.0,
        },
        ViewScale::Orbit { dist_pc } => {
            let l = dist_pc.max(1e-12).log10();
            match id {
                LayerId::Belts => 1.0 - smooth(l, -0.5, 1.0),
                LayerId::Stars => 1.0 - smooth(l, 3.0, 4.3),
                LayerId::MilkyWay => smooth(l, 2.0, 3.5) * (1.0 - smooth(l, 5.0, 5.8)),
                LayerId::LocalGroup => smooth(l, 4.5, 5.5) * (1.0 - smooth(l, 6.8, 7.6)),
                LayerId::Web => smooth(l, 6.5, 7.5),
            }
        }
    };
    a as f32
}

/// Magnitude that maps to full star-sprite brightness. The sky shows stars to about magnitude 6.5 (brighter with the
/// user's brightness setting); in orbit the limit rises with distance (auto-exposure) so that stars around the target
/// stay visible as the camera pulls out.
#[must_use]
pub fn star_mag_limit(v: ViewScale, brightness: f64) -> f32 {
    let finite = |x: f64, default: f64| if x.is_finite() { x } else { default };
    let base = 6.5 + 2.5 * finite(brightness, 1.0).clamp(0.2, 3.0).log10();
    let m = match v {
        ViewScale::Sky { fov_deg } => {
            base + 0.6 * (70.0 / finite(fov_deg, 70.0).clamp(1.0, 120.0)).log10() * 2.5
        }
        ViewScale::Orbit { dist_pc } => {
            base + (5.0 * (finite(dist_pc, 10.0).max(10.0) / 10.0).log10()).min(16.0)
        }
    };
    m as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn a(id: LayerId, d: f64) -> f32 {
        layer_alpha(id, ViewScale::Orbit { dist_pc: d })
    }

    #[test]
    fn every_scale_has_something_to_show_and_alpha_is_bounded() {
        for k in -10..=10 {
            let d = 10f64.powf(f64::from(k));
            let total: f32 = LayerId::ALL.iter().map(|l| a(*l, d)).sum();
            assert!(total > 0.5, "empty screen at {d} pc ({total})");
            for l in LayerId::ALL {
                assert!((0.0..=1.0).contains(&a(l, d)), "{l:?} at {d}");
            }
        }
    }

    #[test]
    fn rungs_show_their_own_layer_and_hide_the_wrong_ones() {
        // Solar System rung: belts yes, galaxy no.
        assert!(a(LayerId::Belts, 3e-4) > 0.99 && a(LayerId::MilkyWay, 3e-4) == 0.0);
        // Neighbourhood: stars yes, belts no.
        assert!(a(LayerId::Stars, 45.0) > 0.99 && a(LayerId::Belts, 45.0) == 0.0);
        // Galaxy: Milky Way yes, stars gone.
        assert!(a(LayerId::MilkyWay, 4.2e4) > 0.99 && a(LayerId::Stars, 4.2e4) == 0.0);
        // Local Group: group yes, Milky Way cloud gone, web not yet.
        assert!(
            a(LayerId::LocalGroup, 1.9e6) > 0.99
                && a(LayerId::MilkyWay, 1.9e6) == 0.0
                && a(LayerId::Web, 1.9e6) == 0.0
        );
        // Cosmos: web yes, group gone.
        assert!(a(LayerId::Web, 2.4e9) > 0.99 && a(LayerId::LocalGroup, 2.4e9) == 0.0);
    }

    #[test]
    fn sky_view_shows_stars_and_a_dim_milky_way_only() {
        let v = ViewScale::Sky { fov_deg: 70.0 };
        assert_eq!(layer_alpha(LayerId::Stars, v), 1.0);
        assert!(layer_alpha(LayerId::MilkyWay, v) > 0.0 && layer_alpha(LayerId::MilkyWay, v) < 1.0);
        assert_eq!(layer_alpha(LayerId::Web, v), 0.0);
    }

    #[test]
    fn exposure_grows_with_distance_and_with_the_brightness_setting() {
        let sky = |f| star_mag_limit(ViewScale::Sky { fov_deg: f }, 1.0);
        assert!(
            (sky(70.0) - 6.5).abs() < 1e-3,
            "naked-eye limit at the default field of view"
        );
        assert!(sky(10.0) > sky(70.0), "zooming in reveals fainter stars");
        let orbit = |d| star_mag_limit(ViewScale::Orbit { dist_pc: d }, 1.0);
        assert!(orbit(1000.0) > orbit(10.0));
        assert!(star_mag_limit(ViewScale::Sky { fov_deg: 70.0 }, 2.0) > sky(70.0));
        assert!(star_mag_limit(ViewScale::Orbit { dist_pc: f64::NAN }, f64::NAN).is_finite());
    }
}
