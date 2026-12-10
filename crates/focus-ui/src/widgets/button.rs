//! A flat terminal-style button painted with the theme colours.

use egui::{Align2, Id, Rect, Sense, Stroke, StrokeKind, Ui};

use crate::style::{UiColors, bold};

/// Paints a button in `rect` and returns `true` when it was clicked this frame.
///
/// `id_salt` must be stable and unique per button (it keeps hover/click state across frames); `enabled = false`
/// draws it dimmed and never reports a click.
pub fn flat_button(
    ui: &Ui,
    rect: Rect,
    id_salt: impl std::hash::Hash + std::fmt::Debug,
    label: &str,
    enabled: bool,
    colors: &UiColors,
    unit: f32,
) -> bool {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let response = ui.interact(rect, Id::unique(("flat_button", id_salt)), sense);
    let hot = enabled && response.hovered();
    let painter = ui.painter();
    painter.rect_filled(
        rect,
        0.0,
        if hot {
            UiColors::fade(colors.accent, 0.22)
        } else {
            UiColors::fade(colors.surface, 0.6)
        },
    );
    painter.rect_stroke(
        rect,
        0.0,
        Stroke::new(1.0, if hot { colors.accent } else { colors.grid }),
        StrokeKind::Inside,
    );
    let text_color = match (enabled, hot) {
        (false, _) => UiColors::fade(colors.secondary, 0.45),
        (true, true) => colors.primary,
        (true, false) => colors.secondary,
    };
    painter.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        bold(11.0 * unit),
        text_color,
    );
    enabled && response.clicked()
}

/// Width needed by a button with `label` at the given UI scale.
#[must_use]
pub fn button_width(ui: &Ui, label: &str, unit: f32) -> f32 {
    ui.painter()
        .layout_no_wrap(label.to_owned(), bold(11.0 * unit), egui::Color32::WHITE)
        .size()
        .x
        + 22.0 * unit
}
