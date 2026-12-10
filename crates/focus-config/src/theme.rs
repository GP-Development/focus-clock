//! Theme definitions. A theme is plain data; arbitrary user palettes use the same schema as built-ins.

use serde::{Deserialize, Serialize};

use crate::color::{Rgb, contrast_ratio};
use crate::schema::{Correction, clamp, clean_text, correction, section};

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

/// Text scale (`[typography]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Typography {
    /// Multiplies the UI scale (text *and* the chrome measured in text units). `0.8..=1.5`.
    pub scale: f64,
}

impl Default for Typography {
    fn default() -> Self {
        Self { scale: 1.0 }
    }
}

/// Panel border style.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum BorderKind {
    /// A single hairline rectangle.
    #[default]
    Square,
    /// A single line with rounded corners.
    Rounded,
    /// Two nested lines.
    Double,
}

/// Panel borders (`[borders]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Borders {
    /// Line style.
    pub style: BorderKind,
    /// Line width in points at 1080p. `0.5..=4`.
    pub width: f64,
    /// Corner brackets in the accent colour.
    pub brackets: bool,
}

impl Default for Borders {
    fn default() -> Self {
        Self {
            style: BorderKind::Square,
            width: 1.0,
            brackets: true,
        }
    }
}

/// Spacing (`[spacing]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Spacing {
    /// Multiplies margins, gaps and panel padding. `0.6..=1.6`.
    pub density: f64,
}

impl Default for Spacing {
    fn default() -> Self {
        Self { density: 1.0 }
    }
}

/// A character ramp the ASCII panel can shade with.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RampId {
    /// ` .:-=+*#%@`
    #[default]
    Standard,
    /// 70-level detailed ramp.
    Fine,
    /// Unicode shade blocks.
    Blocks,
    /// Soft dots.
    Dots,
}

/// Which palette colour the bright end of the ASCII scene uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum TintRole {
    /// `palette.primary`.
    #[default]
    Primary,
    /// `palette.accent`.
    Accent,
    /// `palette.secondary`.
    Secondary,
}

/// ASCII panel defaults (`[ascii]` in a theme file).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct AsciiStyle {
    /// Default ramp (the user's `[ascii] ramp` in `config.toml` may override it).
    pub ramp: RampId,
    /// Bright-end colour role.
    pub tint: TintRole,
}

/// Animation (`[animation]`).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AnimationStyle {
    /// Multiplies the user's animation speed; it can never revive a speed the user set to 0 (reduced motion).
    /// `0.25..=2`.
    pub speed: f64,
}

impl Default for AnimationStyle {
    fn default() -> Self {
        Self { speed: 1.0 }
    }
}

/// Longest accepted theme id.
pub const MAX_THEME_ID_CHARS: usize = 32;
/// Longest accepted theme display name.
pub const MAX_THEME_NAME_CHARS: usize = 32;
/// A theme whose primary or accent colour contrasts less than this with the background is refused
/// (WCAG "large text" level): a theme must not be able to make the interface unreadable.
pub const MIN_CONTRAST: f64 = 3.0;

/// Whether `id` is a valid theme id: 1–32 characters of `a-z 0-9 _ -`.
#[must_use]
pub fn is_theme_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= MAX_THEME_ID_CHARS
        && id
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'_' | b'-'))
}

/// A complete visual theme: identity, palette and look-and-feel.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Theme {
    /// Stable machine id referenced from `config.toml` (`theme = "chronos"`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// Colours.
    pub palette: Palette,
    /// Text scale.
    #[serde(default)]
    pub typography: Typography,
    /// Panel borders.
    #[serde(default)]
    pub borders: Borders,
    /// Spacing.
    #[serde(default)]
    pub spacing: Spacing,
    /// ASCII panel defaults.
    #[serde(default)]
    pub ascii: AsciiStyle,
    /// Animation.
    #[serde(default)]
    pub animation: AnimationStyle,
}

/// Id of the default theme.
pub const DEFAULT_THEME_ID: &str = "chronos";

const CHRONOS_TOML: &str = include_str!("../../../assets/themes/chronos.toml");
const AMBER_TOML: &str = include_str!("../../../assets/themes/amber.toml");
const ICE_TOML: &str = include_str!("../../../assets/themes/ice.toml");

impl Theme {
    /// Parses and validates a theme document (the **untrusted** path used for user theme files).
    ///
    /// * `id`, `name` and `[palette]` are required and strict: a bad colour, a bad id, or a palette that fails the
    ///   contrast check rejects the whole theme.
    /// * The look-and-feel sections are optional and lenient: a malformed section falls back to its defaults and out
    ///   of range numbers are clamped; each repair is returned as a [`Correction`].
    ///
    /// # Errors
    /// A one-line reason when the theme must be rejected.
    pub fn parse(s: &str) -> Result<(Self, Vec<Correction>), String> {
        let table: toml::Table = s
            .parse()
            .map_err(|e: toml::de::Error| first_line(&e.to_string()))?;
        let id = table
            .get("id")
            .and_then(toml::Value::as_str)
            .ok_or("missing `id`")?;
        if !is_theme_id(id) {
            return Err(format!(
                "invalid id (use 1-{MAX_THEME_ID_CHARS} of a-z 0-9 _ -)"
            ));
        }
        let name = table
            .get("name")
            .and_then(toml::Value::as_str)
            .and_then(|n| clean_text(n, MAX_THEME_NAME_CHARS))
            .unwrap_or_else(|| id.to_uppercase());
        let palette: Palette = table
            .get("palette")
            .ok_or("missing [palette]")?
            .clone()
            .try_into()
            .map_err(|e: toml::de::Error| format!("[palette]: {}", first_line(&e.to_string())))?;

        let mut corrections = Vec::new();
        let mut theme = Self {
            id: id.to_owned(),
            name,
            palette,
            typography: section(&table, "typography", &mut corrections),
            borders: section(&table, "borders", &mut corrections),
            spacing: section(&table, "spacing", &mut corrections),
            ascii: section(&table, "ascii", &mut corrections),
            animation: section(&table, "animation", &mut corrections),
        };
        theme.check_contrast()?;
        corrections.extend(theme.clamp_look());
        Ok((theme, corrections))
    }

    /// Parses a theme document, discarding the list of repairs.
    ///
    /// # Errors
    /// The reason the theme was rejected.
    pub fn from_toml_str(s: &str) -> Result<Self, String> {
        Self::parse(s).map(|(t, _)| t)
    }

    /// Refuses palettes that would make the interface unreadable.
    fn check_contrast(&self) -> Result<(), String> {
        let p = &self.palette;
        for (role, colour) in [("primary", p.primary), ("accent", p.accent)] {
            let ratio = contrast_ratio(colour, p.background);
            if ratio < MIN_CONTRAST {
                return Err(format!(
                    "{role} text contrast against the background is {ratio:.1}:1 (minimum {MIN_CONTRAST}:1)"
                ));
            }
        }
        Ok(())
    }

    /// Clamps every numeric look-and-feel value into its documented range.
    fn clamp_look(&mut self) -> Vec<Correction> {
        let mut out = Vec::new();
        let d = Self::chronos_defaults();
        clamp(
            &mut self.typography.scale,
            0.8,
            1.5,
            d.typography.scale,
            "typography.scale",
            &mut out,
        );
        clamp(
            &mut self.borders.width,
            0.5,
            4.0,
            d.borders.width,
            "borders.width",
            &mut out,
        );
        clamp(
            &mut self.spacing.density,
            0.6,
            1.6,
            d.spacing.density,
            "spacing.density",
            &mut out,
        );
        clamp(
            &mut self.animation.speed,
            0.25,
            2.0,
            d.animation.speed,
            "animation.speed",
            &mut out,
        );
        if !out.is_empty() {
            out.insert(0, correction("theme", "look-and-feel values were repaired"));
        }
        out
    }

    fn chronos_defaults() -> Self {
        Self {
            id: DEFAULT_THEME_ID.to_owned(),
            name: "CHRONOS".to_owned(),
            palette: Palette::CHRONOS,
            typography: Typography::default(),
            borders: Borders::default(),
            spacing: Spacing::default(),
            ascii: AsciiStyle::default(),
            animation: AnimationStyle::default(),
        }
    }

    /// The built-in CHRONOS theme (parsed from the embedded `assets/themes/chronos.toml`; if that were ever
    /// invalid the hard-coded [`Palette::CHRONOS`] is used, and a test guarantees the two agree).
    #[must_use]
    pub fn chronos() -> Self {
        Self::from_toml_str(CHRONOS_TOML).unwrap_or_else(|e| {
            tracing::error!("embedded CHRONOS theme is invalid ({e}); using built-in palette");
            Self::chronos_defaults()
        })
    }

    /// Every theme shipped inside the binary (CHRONOS first). Invalid embedded files are skipped (tests make sure
    /// none is).
    #[must_use]
    pub fn builtins() -> Vec<Self> {
        let mut v = vec![Self::chronos()];
        for (label, text) in [("amber", AMBER_TOML), ("ice", ICE_TOML)] {
            match Self::from_toml_str(text) {
                Ok(t) => v.push(t),
                Err(e) => tracing::error!("embedded theme {label} is invalid ({e}); skipped"),
            }
        }
        v
    }

    /// Looks up a built-in theme by id.
    #[must_use]
    pub fn builtin(id: &str) -> Option<Self> {
        Self::builtins().into_iter().find(|t| t.id == id)
    }

    /// Resolves `id` to a built-in theme, falling back to CHRONOS for unknown ids. (User themes are resolved by
    /// [`crate::ThemeCatalog`].)
    #[must_use]
    pub fn resolve(id: &str) -> Self {
        Self::builtin(id).unwrap_or_else(|| {
            tracing::warn!("unknown theme {id:?}; using CHRONOS");
            Self::chronos()
        })
    }
}

fn first_line(s: &str) -> String {
    s.lines().next().unwrap_or("").chars().take(120).collect()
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

    #[test]
    fn builtin_themes_all_parse_and_pass_the_contrast_rule() {
        let all = Theme::builtins();
        assert_eq!(all.len(), 3, "chronos, amber, ice");
        let mut ids: Vec<_> = all.iter().map(|t| t.id.as_str()).collect();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), 3, "ids must be unique");
        for t in &all {
            assert!(is_theme_id(&t.id));
            assert!(t.check_contrast().is_ok(), "{}", t.id);
            let mut again = t.clone();
            assert!(
                again.clamp_look().is_empty(),
                "{} has out-of-range values",
                t.id
            );
        }
        assert_eq!(all[0].id, DEFAULT_THEME_ID);
    }

    #[test]
    fn look_sections_are_optional_and_default() {
        let doc = r##"
            id = "plain"
            name = "Plain"
            [palette]
            background = "#000000"
            surface = "#111111"
            primary = "#FFFFFF"
            accent = "#FFFF00"
            secondary = "#888888"
            grid = "#333333"
            warning = "#FF0000"
        "##;
        let (t, c) = Theme::parse(doc).unwrap();
        assert!(c.is_empty());
        assert_eq!(t.typography, Typography::default());
        assert_eq!(t.borders, Borders::default());
        assert_eq!(t.ascii, AsciiStyle::default());
    }

    fn doc_with(extra: &str) -> String {
        format!(
            "id = \"t\"\nname = \"T\"\n{extra}\n[palette]\nbackground = \"#000000\"\nsurface = \"#111111\"\nprimary = \"#FFFFFF\"\naccent = \"#FFFF00\"\nsecondary = \"#888888\"\ngrid = \"#333333\"\nwarning = \"#FF0000\"\n"
        )
    }

    #[test]
    fn out_of_range_look_values_are_clamped_and_reported() {
        let doc = doc_with(
            "[typography]\nscale = 40.0\n[borders]\nwidth = -3.0\nstyle = \"double\"\n[spacing]\ndensity = 0.0\n[animation]\nspeed = 1e9\n",
        );
        let (t, c) = Theme::parse(&doc).unwrap();
        assert_eq!(t.typography.scale, 1.5);
        assert_eq!(t.borders.width, 0.5);
        assert_eq!(t.borders.style, BorderKind::Double);
        assert_eq!(t.spacing.density, 0.6);
        assert_eq!(t.animation.speed, 2.0);
        assert!(c.len() >= 5, "{c:?}");
    }

    #[test]
    fn malformed_optional_section_falls_back_without_rejecting_the_theme() {
        let doc = doc_with("typography = 5\n[borders]\nstyle = \"zigzag\"\n");
        let (t, c) = Theme::parse(&doc).unwrap();
        assert_eq!(t.typography, Typography::default());
        assert_eq!(t.borders, Borders::default());
        assert_eq!(c.len(), 2);
    }

    #[test]
    fn invisible_palettes_are_rejected() {
        // Primary text identical to the background.
        let doc = doc_with("").replace("primary = \"#FFFFFF\"", "primary = \"#000000\"");
        let err = Theme::parse(&doc).unwrap_err();
        assert!(err.contains("primary") && err.contains("contrast"), "{err}");
        let doc = doc_with("").replace("accent = \"#FFFF00\"", "accent = \"#050505\"");
        assert!(Theme::parse(&doc).unwrap_err().contains("accent"));
    }

    #[test]
    fn hostile_ids_and_names_are_handled() {
        for bad in ["", "A", "has space", "../x", "a/b", "ünï", &"a".repeat(33)] {
            let doc = doc_with("").replace("id = \"t\"", &format!("id = {bad:?}"));
            assert!(Theme::parse(&doc).is_err(), "{bad:?}");
        }
        let doc = doc_with("").replace("name = \"T\"", "name = \"\\u001b[31mRED\\u0007\"");
        let (t, _) = Theme::parse(&doc).unwrap();
        assert_eq!(t.name, "[31mRED");
        assert!(!t.name.chars().any(char::is_control));
        let long = doc_with("").replace("name = \"T\"", &format!("name = \"{}\"", "N".repeat(500)));
        assert_eq!(
            Theme::parse(&long).unwrap().0.name.chars().count(),
            MAX_THEME_NAME_CHARS
        );
    }

    #[test]
    fn missing_or_wrong_required_parts_are_rejected() {
        assert!(Theme::parse("name = 'x'\n[palette]\n").is_err());
        assert!(Theme::parse("id = 'x'\nname = 'x'\n").is_err());
        assert!(Theme::parse("id = 5\n").is_err());
        assert!(Theme::parse("not toml at all [").is_err());
    }
}
