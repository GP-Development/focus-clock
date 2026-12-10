//! # focus-renderer
//!
//! Custom GPU rendering for Focus Clock, integrated into egui's own wgpu render pass through
//! [`egui_wgpu::CallbackTrait`] (ADR-0001). This crate owns **no application state**: each frame the UI passes an
//! [`EffectParams`] value and chooses a [`Pass`].
//!
//! * Call [`register`] once after eframe creates the wgpu device (uses eframe's device — no second device).
//! * Each frame, add [`paint_callback`] shapes: [`Pass::Background`] first (behind the UI) and
//!   [`Pass::Overlay`] last (over the UI).
//!
//! Shaders live in `assets/shaders/` and are embedded; they are validated by naga in this crate's tests.

mod gpu;
mod params;
mod post;
mod stars;

pub use gpu::{Pass, paint_callback, register};
pub use params::{EffectColors, EffectParams, UNIFORM_SIZE};
pub use post::{
    POST_UNIFORM_SIZE, PostFrame, PostParams, mirror_textures, post_callback, register_post,
};
pub use stars::{
    CloudData, CloudParams, LayerDraw, MAX_CLOUD_VERTICES, STARS_UNIFORM_SIZE, STARS_VERTEX_SIZE,
    StarVertex, stars_callback,
};

/// WGSL source of the background/overlay shader module (embedded from `assets/shaders/background.wgsl`).
pub const BACKGROUND_WGSL: &str = include_str!("../../../assets/shaders/background.wgsl");

/// WGSL source of the STARS-page point-sprite shader module (embedded from `assets/shaders/stars.wgsl`).
pub const STARS_WGSL: &str = include_str!("../../../assets/shaders/stars.wgsl");

/// WGSL source of the post-processing shader module (embedded from `assets/shaders/post.wgsl`).
pub const POST_WGSL: &str = include_str!("../../../assets/shaders/post.wgsl");

#[cfg(test)]
mod shader_tests {
    use super::*;
    use naga::valid::{Capabilities, ValidationFlags, Validator};

    fn parse() -> naga::Module {
        naga::front::wgsl::parse_str(BACKGROUND_WGSL).expect("background.wgsl must parse")
    }

    #[test]
    fn background_shader_parses_and_validates() {
        let module = parse();
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .expect("background.wgsl must validate");
    }

    #[test]
    fn expected_entry_points_exist() {
        let module = parse();
        let names: Vec<&str> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        for expected in ["vs_fullscreen", "fs_background", "fs_overlay"] {
            assert!(
                names.contains(&expected),
                "missing entry point {expected}; have {names:?}"
            );
        }
    }

    #[test]
    fn wgsl_params_struct_matches_rust_uniform_size() {
        let module = parse();
        let span = module
            .types
            .iter()
            .find_map(|(_, ty)| match (&ty.name, &ty.inner) {
                (Some(name), naga::TypeInner::Struct { span, .. }) if name == "Params" => {
                    Some(*span)
                }
                _ => None,
            })
            .expect("Params struct must exist");
        assert_eq!(span as usize, UNIFORM_SIZE);
    }

    #[test]
    fn stars_shader_validates_and_matches_the_uniform_size() {
        let module = naga::front::wgsl::parse_str(STARS_WGSL).expect("stars.wgsl must parse");
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .expect("stars.wgsl must validate");
        let names: Vec<&str> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        for expected in ["vs_main", "fs_main"] {
            assert!(
                names.contains(&expected),
                "missing {expected}; have {names:?}"
            );
        }
        let span = module
            .types
            .iter()
            .find_map(|(_, ty)| match (&ty.name, &ty.inner) {
                (Some(n), naga::TypeInner::Struct { span, .. }) if n == "Params" => Some(*span),
                _ => None,
            })
            .expect("Params struct must exist");
        assert_eq!(span as usize, STARS_UNIFORM_SIZE);
    }

    #[test]
    fn post_shader_validates_and_matches_the_uniform_size() {
        let module = naga::front::wgsl::parse_str(POST_WGSL).expect("post.wgsl must parse");
        Validator::new(ValidationFlags::all(), Capabilities::empty())
            .validate(&module)
            .expect("post.wgsl must validate");
        let names: Vec<&str> = module
            .entry_points
            .iter()
            .map(|e| e.name.as_str())
            .collect();
        for expected in ["vs_fullscreen", "fs_bright", "fs_down", "fs_post"] {
            assert!(
                names.contains(&expected),
                "missing {expected}; have {names:?}"
            );
        }
        let span = module
            .types
            .iter()
            .find_map(|(_, ty)| match (&ty.name, &ty.inner) {
                (Some(n), naga::TypeInner::Struct { span, .. }) if n == "Post" => Some(*span),
                _ => None,
            })
            .expect("Post struct must exist");
        assert_eq!(span as usize, POST_UNIFORM_SIZE);
    }
}
