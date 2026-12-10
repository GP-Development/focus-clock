//! Theme definitions. A theme is plain data; arbitrary user palettes use the same schema as built-ins.

use serde::{Deserialize, Serialize};

use crate::color::Rgb;

/// The seven colour roles every theme defines.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Palette {
    /// Window/background colour.
    pub background: Rgb,
    /// Panel fill.
    pub surface: Rgb,
    /// Primary text and numerals.
    pub primary: Rgb,
    /// Highlights, selections, active elements.
    pub accent: Rgb,
    /// Secondary/dim text.
    pub secondary: Rgb,
    /// Fine grid lines and borders.
    pub grid: Rgb,
    /// Warnings and recovery notices.
    pub warning: Rgb,
}

impl Palette {
    /// The CHRONOS palette exactly as specified in `docs/PRODUCT_SPEC.md`.
    pub const CHRONOS: Self = Self {
        background: Rgb::new(0x08, 0x0D, 0x10),
        surface: Rgb::new(0x10, 0x1B, 0x19),
        primary: Rgb::new(0xD5, 0xF2, 0xD6),
        accent: Rgb::new(0xA7, 0xD6, 0xA0),
        secondary: Rgb::new(0x66, 0x84, 0x7D),
        grid: Rgb::new(0x24, 0x40, 0x39),
        warning: Rgb::new(0xE8, 0xB6, 0x6B),
    };
}

/// A complete visual theme (currently: identity + palette; typography/borders/etc. are planned).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Theme {
    /// Stable machine id referenced from `config.toml` (`theme = "chronos"`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Colours.
    pub palette: Palette,
}

/// Id of the default theme.
pub const DEFAULT_THEME_ID: &str = "chronos";

const CHRONOS_TOML: &str = include_str!("../../../assets/themes/chronos.toml");

impl Theme {
    /// Parses a theme document.
    ///
    /// # Errors
    /// Returns the TOML error text if the document is malformed or has an invalid colour.
    pub fn from_toml_str(s: &str) -> Result<Self, String> {
        toml::from_str(s).map_err(|e| e.to_string())
    }

    /// The built-in CHRONOS theme (parsed from the embedded `assets/themes/chronos.toml`; if that were ever
    /// invalid the hard-coded [`Palette::CHRONOS`] is used, and a test guarantees the two agree).
    #[must_use]
    pub fn chronos() -> Self {
        Self::from_toml_str(CHRONOS_TOML).unwrap_or_else(|e| {
            tracing::error!("embedded CHRONOS theme is invalid ({e}); using built-in palette");
            Self {
                id: DEFAULT_THEME_ID.to_owned(),
                name: "CHRONOS".to_owned(),
                palette: Palette::CHRONOS,
            }
        })
    }

    /// Looks up a built-in theme by id.
    #[must_use]
    pub fn builtin(id: &str) -> Option<Self> {
        (id == DEFAULT_THEME_ID).then(Self::chronos)
    }

    /// Resolves `id` to a theme, falling back to CHRONOS for unknown ids.
    #[must_use]
    pub fn resolve(id: &str) -> Self {
        Self::builtin(id).unwrap_or_else(|| {
            tracing::warn!("unknown theme {id:?}; using CHRONOS");
            Self::chronos()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_chronos_parses_and_matches_the_spec_palette() {
        let t = Theme::from_toml_str(CHRONOS_TOML).expect("embedded theme must parse");
        assert_eq!(t.id, DEFAULT_THEME_ID);
        assert_eq!(t.palette, Palette::CHRONOS);
        assert_eq!(t.palette.background.to_hex(), "#080D10");
        assert_eq!(t.palette.surface.to_hex(), "#101B19");
        assert_eq!(t.palette.primary.to_hex(), "#D5F2D6");
        assert_eq!(t.palette.accent.to_hex(), "#A7D6A0");
        assert_eq!(t.palette.secondary.to_hex(), "#66847D");
        assert_eq!(t.palette.grid.to_hex(), "#244039");
        assert_eq!(t.palette.warning.to_hex(), "#E8B66B");
    }

    #[test]
    fn arbitrary_user_palette_parses() {
        let doc = r##"
            id = "amber"
            name = "Amber"
            [palette]
            background = "#000000"
            surface = "#111111"
            primary = "#FFB000"
            accent = "#FF8000"
            secondary = "#996600"
            grid = "#331F00"
            warning = "#FF0000"
        "##;
        let t = Theme::from_toml_str(doc).unwrap();
        assert_eq!(t.palette.primary, Rgb::new(0xFF, 0xB0, 0x00));
    }

    #[test]
    fn bad_colour_is_a_load_error() {
        let doc = "id='x'\nname='x'\n[palette]\nbackground='red'\n";
        assert!(Theme::from_toml_str(doc).is_err());
    }

    #[test]
    fn unknown_theme_falls_back_to_chronos() {
        assert_eq!(Theme::resolve("does-not-exist").id, DEFAULT_THEME_ID);
        assert!(Theme::builtin("nope").is_none());
    }
}
