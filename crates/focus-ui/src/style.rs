//! Fonts, colours and the egui style for the CHRONOS look.

use egui::{Color32, Context, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle};
use focus_config::{Palette, Rgb};

/// Name of the bundled regular face.
const MONO_REGULAR: &str = "JetBrainsMono-Regular";
/// Name of the bundled bold face.
const MONO_BOLD: &str = "JetBrainsMono-Bold";

/// A font id in the regular monospace face.
#[must_use]
pub fn mono(size: f32) -> FontId {
    FontId::new(size, FontFamily::Monospace)
}

/// A font id in the bold monospace face.
#[must_use]
pub fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(MONO_BOLD.into()))
}

/// Registers the bundled JetBrains Mono faces. egui's built-in fonts stay as fallbacks for missing glyphs.
pub fn install_fonts(ctx: &Context) {
    let mut fonts = FontDefinitions::default();
    fonts.font_data.insert(
        MONO_REGULAR.to_owned(),
        FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Regular.ttf"
        ))
        .into(),
    );
    fonts.font_data.insert(
        MONO_BOLD.to_owned(),
        FontData::from_static(include_bytes!(
            "../../../assets/fonts/JetBrainsMono-Bold.ttf"
        ))
        .into(),
    );

    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        fonts
            .families
            .entry(family)
            .or_default()
            .insert(0, MONO_REGULAR.to_owned());
    }
    // Bold family: bold face first, then whatever monospace fallbacks exist.
    let mut bold_chain = vec![MONO_BOLD.to_owned()];
    if let Some(fallbacks) = fonts.families.get(&FontFamily::Monospace) {
        bold_chain.extend(fallbacks.iter().cloned());
    }
    fonts
        .families
        .insert(FontFamily::Name(MONO_BOLD.into()), bold_chain);
    ctx.set_fonts(fonts);
}

/// Palette converted to egui colours, plus small helpers. Derived once per theme change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UiColors {
    /// Window background.
    pub background: Color32,
    /// Panel fill.
    pub surface: Color32,
    /// Primary text/numerals.
    pub primary: Color32,
    /// Accent.
    pub accent: Color32,
    /// Secondary/dim text.
    pub secondary: Color32,
    /// Grid lines/borders.
    pub grid: Color32,
    /// Warnings.
    pub warning: Color32,
}

fn c32(c: Rgb) -> Color32 {
    Color32::from_rgb(c.r, c.g, c.b)
}

impl UiColors {
    /// Converts a theme palette.
    #[must_use]
    pub fn from_palette(p: &Palette) -> Self {
        Self {
            background: c32(p.background),
            surface: c32(p.surface),
            primary: c32(p.primary),
            accent: c32(p.accent),
            secondary: c32(p.secondary),
            grid: c32(p.grid),
            warning: c32(p.warning),
        }
    }

    /// `c` with its alpha scaled by `a` (`0..=1`).
    #[must_use]
    pub fn fade(c: Color32, a: f32) -> Color32 {
        c.gamma_multiply(a.clamp(0.0, 1.0))
    }

    /// Linear blend between two colours in gamma space (`t = 0` → `a`, `t = 1` → `b`).
    #[must_use]
    pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
        let t = t.clamp(0.0, 1.0);
        let l = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
        Color32::from_rgb(l(a.r(), b.r()), l(a.g(), b.g()), l(a.b(), b.b()))
    }
}

/// Applies the CHRONOS look to egui's visuals and text styles. `unit` is `screen_height / 1080` (clamped).
pub fn apply(ctx: &Context, colors: &UiColors, unit: f32) {
    let u = unit;
    ctx.all_styles_mut(|style| {
        let v = &mut style.visuals;
        v.dark_mode = true;
        v.panel_fill = Color32::TRANSPARENT;
        v.window_fill = UiColors::mix(colors.background, colors.surface, 0.85);
        v.window_stroke = Stroke::new(1.0, colors.grid);
        v.window_corner_radius = egui::CornerRadius::ZERO;
        v.menu_corner_radius = egui::CornerRadius::ZERO;
        v.window_shadow = egui::Shadow::NONE;
        v.popup_shadow = egui::Shadow::NONE;
        v.extreme_bg_color = colors.background;
        v.faint_bg_color = colors.surface;
        v.hyperlink_color = colors.accent;
        v.warn_fg_color = colors.warning;
        v.override_text_color = None;

        let w = &mut v.widgets;
        w.noninteractive.bg_fill = colors.surface;
        w.noninteractive.weak_bg_fill = colors.surface;
        w.noninteractive.bg_stroke = Stroke::new(1.0, colors.grid);
        w.noninteractive.fg_stroke = Stroke::new(1.0, colors.secondary);

        w.inactive.bg_fill = colors.surface;
        w.inactive.weak_bg_fill = colors.surface;
        w.inactive.bg_stroke = Stroke::new(1.0, colors.grid);
        w.inactive.fg_stroke = Stroke::new(1.0, colors.primary);

        w.hovered.bg_fill = UiColors::mix(colors.surface, colors.grid, 0.6);
        w.hovered.weak_bg_fill = w.hovered.bg_fill;
        w.hovered.bg_stroke = Stroke::new(1.0, colors.accent);
        w.hovered.fg_stroke = Stroke::new(1.5, colors.primary);

        w.active.bg_fill = UiColors::mix(colors.surface, colors.accent, 0.35);
        w.active.weak_bg_fill = w.active.bg_fill;
        w.active.bg_stroke = Stroke::new(1.0, colors.accent);
        w.active.fg_stroke = Stroke::new(1.5, colors.primary);

        w.open = w.active;
        for ws in [
            &mut w.noninteractive,
            &mut w.inactive,
            &mut w.hovered,
            &mut w.active,
            &mut w.open,
        ] {
            ws.corner_radius = egui::CornerRadius::ZERO;
            ws.expansion = 0.0;
        }

        // The selection stroke doubles as the keyboard-focus ring: make it obvious.
        v.selection.bg_fill = UiColors::fade(colors.accent, 0.35);
        v.selection.stroke = Stroke::new(2.0, colors.accent);

        style.spacing.item_spacing = egui::vec2(10.0 * u, 8.0 * u);
        style.spacing.button_padding = egui::vec2(10.0 * u, 4.0 * u);
        style.spacing.interact_size.y = 24.0 * u;
        style.spacing.slider_width = 180.0 * u;
        style.spacing.icon_width = 16.0 * u;
        style.spacing.window_margin = egui::Margin::same((14.0 * u).round() as i8);

        style.text_styles.insert(TextStyle::Body, mono(14.0 * u));
        style.text_styles.insert(TextStyle::Button, mono(14.0 * u));
        style.text_styles.insert(TextStyle::Small, mono(11.0 * u));
        style
            .text_styles
            .insert(TextStyle::Monospace, mono(14.0 * u));
        style.text_styles.insert(TextStyle::Heading, bold(18.0 * u));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mix_endpoints() {
        let a = Color32::from_rgb(0, 0, 0);
        let b = Color32::from_rgb(200, 100, 50);
        assert_eq!(UiColors::mix(a, b, 0.0), a);
        assert_eq!(UiColors::mix(a, b, 1.0), b);
        assert_eq!(UiColors::mix(a, b, 9.0), b);
    }

    #[test]
    fn palette_converts_exactly() {
        let c = UiColors::from_palette(&Palette::CHRONOS);
        assert_eq!(c.background, Color32::from_rgb(0x08, 0x0D, 0x10));
        assert_eq!(c.primary, Color32::from_rgb(0xD5, 0xF2, 0xD6));
    }
}
