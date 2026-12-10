//! The CPU-side description of the background/overlay uniform block.
//!
//! The WGSL `Params` struct is eight `vec4<f32>` (128 bytes). Using only `vec4`s means there is no implicit
//! padding to get wrong, and the bytes are produced with safe `f32::to_ne_bytes` (the workspace forbids `unsafe`,
//! so `bytemuck` derives are not used). A unit test checks the WGSL struct size against [`UNIFORM_SIZE`].

/// Size in bytes of the uniform block.
pub const UNIFORM_SIZE: usize = 128;

/// Colours used by the shader, each as gamma-space `0..=1` RGB.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectColors {
    /// Clear/background colour.
    pub background: [f32; 3],
    /// Grid line colour.
    pub grid: [f32; 3],
    /// Accent colour (centre glow).
    pub accent: [f32; 3],
    /// Secondary colour (haze, stars).
    pub secondary: [f32; 3],
    /// Primary colour (bright stars, flicker lift).
    pub primary: [f32; 3],
}

/// Everything the effect shaders need for one frame. A pure value; the renderer keeps no authoritative state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct EffectParams {
    /// Size of the painted rectangle in physical pixels.
    pub size_px: [f32; 2],
    /// Animation time in seconds (already scaled by the animation-speed setting).
    pub time_s: f32,
    /// Progress through the local day, `0..=1` (shapes the star brightness: brighter at night).
    pub day_progress: f32,
    /// Starfield intensity `0..=1`.
    pub starfield: f32,
    /// Grid intensity `0..=1`.
    pub grid: f32,
    /// Haze intensity `0..=1`.
    pub haze: f32,
    /// Scanline intensity `0..=1`.
    pub scanlines: f32,
    /// Vignette intensity `0..=1`.
    pub vignette: f32,
    /// Centre-glow intensity `0..=1`.
    pub glow: f32,
    /// Flicker intensity `0..=1`.
    pub flicker: f32,
    /// `true` = full quality; `false` = reduced (no haze, fewer star layers, no flicker) for the Ambient profile.
    pub full_quality: bool,
    /// Palette.
    pub colors: EffectColors,
}

fn sanitize(v: f32) -> f32 {
    if v.is_finite() { v } else { 0.0 }
}

impl EffectParams {
    /// Serialises to the exact WGSL uniform layout. Non-finite floats are replaced by `0.0` so a bad value can
    /// never poison the GPU pipeline with NaNs.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; UNIFORM_SIZE] {
        let c = &self.colors;
        let vec4s: [[f32; 4]; 8] = [
            [
                self.size_px[0],
                self.size_px[1],
                self.time_s,
                self.day_progress,
            ],
            [self.starfield, self.grid, self.haze, self.scanlines],
            [
                self.vignette,
                self.glow,
                self.flicker,
                if self.full_quality { 1.0 } else { 0.0 },
            ],
            [c.background[0], c.background[1], c.background[2], 1.0],
            [c.grid[0], c.grid[1], c.grid[2], 1.0],
            [c.accent[0], c.accent[1], c.accent[2], 1.0],
            [c.secondary[0], c.secondary[1], c.secondary[2], 1.0],
            [c.primary[0], c.primary[1], c.primary[2], 1.0],
        ];
        let mut out = [0_u8; UNIFORM_SIZE];
        for (i, v) in vec4s.iter().flatten().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&sanitize(*v).to_ne_bytes());
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> EffectParams {
        let c = [0.1, 0.2, 0.3];
        EffectParams {
            size_px: [1920.0, 1080.0],
            time_s: 12.5,
            day_progress: 0.25,
            starfield: 0.8,
            grid: 0.6,
            haze: 0.5,
            scanlines: 0.35,
            vignette: 0.6,
            glow: 0.4,
            flicker: 0.1,
            full_quality: true,
            colors: EffectColors {
                background: c,
                grid: c,
                accent: c,
                secondary: c,
                primary: c,
            },
        }
    }

    fn f32_at(bytes: &[u8], index: usize) -> f32 {
        f32::from_ne_bytes(bytes[index * 4..index * 4 + 4].try_into().unwrap())
    }

    #[test]
    fn layout_matches_the_documented_vec4_order() {
        let b = sample().to_bytes();
        assert_eq!(b.len(), 128);
        assert_eq!(f32_at(&b, 0), 1920.0); // res_time.x
        assert_eq!(f32_at(&b, 2), 12.5); // res_time.z = time
        assert_eq!(f32_at(&b, 3), 0.25); // res_time.w = day
        assert_eq!(f32_at(&b, 4), 0.8); // layers_a.x = starfield
        assert_eq!(f32_at(&b, 7), 0.35); // layers_a.w = scanlines
        assert_eq!(f32_at(&b, 11), 1.0); // layers_b.w = quality
        assert_eq!(f32_at(&b, 12), 0.1); // c_bg.r
        assert_eq!(f32_at(&b, 15), 1.0); // c_bg.a
    }

    #[test]
    fn reduced_quality_flag() {
        let mut p = sample();
        p.full_quality = false;
        assert_eq!(f32_at(&p.to_bytes(), 11), 0.0);
    }

    #[test]
    fn non_finite_values_are_neutralised() {
        let mut p = sample();
        p.time_s = f32::NAN;
        p.glow = f32::INFINITY;
        let b = p.to_bytes();
        assert_eq!(f32_at(&b, 2), 0.0);
        assert_eq!(f32_at(&b, 9), 0.0);
    }
}
