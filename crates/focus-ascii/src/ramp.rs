//! Luminance → character ramps ("density palettes").

/// An ordered set of characters from visually darkest to lightest.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ramp {
    chars: Vec<char>,
}

/// Density controls applied to luminance before it indexes a [`Ramp`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Density {
    /// `< 1` brightens mid-tones (denser look), `> 1` darkens them (sparser look). Must be `> 0`.
    pub gamma: f32,
    /// `1.0` = unchanged; larger values expand tones around mid-grey.
    pub contrast: f32,
}

impl Default for Density {
    fn default() -> Self {
        Self {
            gamma: 1.0,
            contrast: 1.0,
        }
    }
}

impl Ramp {
    /// Builds a ramp from `chars` (darkest first). An empty string yields a single space.
    #[must_use]
    pub fn new(chars: &str) -> Self {
        let mut v: Vec<char> = chars.chars().collect();
        if v.is_empty() {
            v.push(' ');
        }
        Self { chars: v }
    }

    /// Classic ASCII shading: ` .:-=+*#%@`.
    #[must_use]
    pub fn standard() -> Self {
        Self::new(" .:-=+*#%@")
    }

    /// High-detail 70-level ASCII ramp.
    #[must_use]
    pub fn fine() -> Self {
        Self::new(" .'`^\",:;Il!i><~+_-?][}{1)(|\\/tfjrxnuvczXYUJCLQ0OZmwqpdbkhao*#MW&8%B@$")
    }

    /// Unicode shade blocks: ` ░▒▓█`.
    #[must_use]
    pub fn blocks() -> Self {
        Self::new(" ░▒▓█")
    }

    /// Soft instrument-like dots: ` ·∙•●`.
    #[must_use]
    pub fn dots() -> Self {
        Self::new(" ·∙•●")
    }

    /// Number of characters (always ≥ 1).
    #[must_use]
    pub fn len(&self) -> usize {
        self.chars.len()
    }

    /// Always `false`: a ramp has at least one character. Provided for API completeness.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        false
    }

    /// The character for luminance `l` (clamped to `0..=1`; NaN → darkest).
    #[must_use]
    pub fn map(&self, l: f32) -> char {
        let l = if l.is_nan() { 0.0 } else { l.clamp(0.0, 1.0) };
        let last = self.chars.len() - 1;
        let idx = (l * last as f32).round() as usize;
        self.chars[idx.min(last)]
    }

    /// Like [`map`](Self::map) after applying `density` (gamma, then contrast).
    #[must_use]
    pub fn map_with(&self, l: f32, density: Density) -> char {
        self.map(apply_density(l, density))
    }
}

/// Applies gamma then contrast to a luminance value, clamping the result to `0..=1`.
#[must_use]
pub fn apply_density(l: f32, density: Density) -> f32 {
    let l = if l.is_nan() { 0.0 } else { l.clamp(0.0, 1.0) };
    let gamma = if density.gamma > 0.0 {
        density.gamma
    } else {
        1.0
    };
    let g = l.powf(gamma);
    ((g - 0.5) * density.contrast + 0.5).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn endpoints_map_to_first_and_last() {
        let r = Ramp::standard();
        assert_eq!(r.map(0.0), ' ');
        assert_eq!(r.map(1.0), '@');
        assert_eq!(r.map(-5.0), ' ');
        assert_eq!(r.map(5.0), '@');
        assert_eq!(r.map(f32::NAN), ' ');
    }

    #[test]
    fn mapping_is_monotonic_in_ramp_index() {
        let r = Ramp::fine();
        let mut last = 0;
        for i in 0..=100 {
            let ch = r.map(i as f32 / 100.0);
            let idx = r.chars.iter().position(|c| *c == ch).unwrap();
            assert!(idx >= last);
            last = idx;
        }
    }

    #[test]
    fn all_presets_are_usable() {
        for r in [Ramp::standard(), Ramp::fine(), Ramp::blocks(), Ramp::dots()] {
            assert!(r.len() >= 2);
            assert_ne!(r.map(0.0), r.map(1.0));
        }
        assert_eq!(Ramp::fine().len(), 70);
    }

    #[test]
    fn empty_input_is_safe() {
        let r = Ramp::new("");
        assert_eq!(r.len(), 1);
        assert_eq!(r.map(0.7), ' ');
    }

    #[test]
    fn gamma_changes_density() {
        let r = Ramp::standard();
        let bright = Density {
            gamma: 0.5,
            contrast: 1.0,
        };
        let dark = Density {
            gamma: 2.0,
            contrast: 1.0,
        };
        let idx = |c: char| r.chars.iter().position(|x| *x == c).unwrap();
        assert!(idx(r.map_with(0.5, bright)) > idx(r.map_with(0.5, dark)));
    }

    #[test]
    fn bad_gamma_falls_back_to_identity() {
        let d = Density {
            gamma: -3.0,
            contrast: 1.0,
        };
        assert!((apply_density(0.25, d) - 0.25).abs() < 1e-6);
    }
}
