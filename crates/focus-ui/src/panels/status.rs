//! Top status bar and bottom key-hint bar.

use egui::{Align2, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, vec2};

use crate::style::{UiColors, bold, mono};

/// Inputs for [`draw_status`].
#[derive(Debug)]
pub struct StatusView<'a> {
    /// Theme display name.
    pub theme_name: &'a str,
    /// Right-aligned zone text, e.g. `Europe/London · UTC+01:00`.
    pub zone_text: &'a str,
    /// Whether the settings overlay is open (highlights the button).
    pub settings_open: bool,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

/// Paints the status bar; returns `true` if the settings button was clicked.
pub fn draw_status(ui: &Ui, rect: Rect, v: &StatusView<'_>) -> bool {
    let (c, u) = (v.colors, v.unit);
    let painter = ui.painter();
    let mid_y = rect.center().y;
    painter.line_segment(
        [rect.left_bottom(), rect.right_bottom()],
        Stroke::new(1.0, c.grid),
    );

    painter.text(
        Pos2::new(rect.min.x, mid_y),
        Align2::LEFT_CENTER,
        "FOCUS CLOCK",
        bold(15.0 * u),
        c.primary,
    );
    let title_w = painter
        .layout_no_wrap("FOCUS CLOCK".to_owned(), bold(15.0 * u), c.primary)
        .size()
        .x;
    painter.text(
        Pos2::new(rect.min.x + title_w + 14.0 * u, mid_y),
        Align2::LEFT_CENTER,
        format!("▪ {}", v.theme_name),
        mono(12.0 * u),
        c.accent,
    );

    // Settings button at the far right.
    let label = "[F1] SETTINGS";
    let font = bold(12.0 * u);
    let galley = painter.layout_no_wrap(label.to_owned(), font.clone(), c.primary);
    let btn = Rect::from_min_size(
        Pos2::new(
            rect.max.x - galley.size().x - 20.0 * u,
            rect.min.y + 3.0 * u,
        ),
        vec2(galley.size().x + 20.0 * u, rect.height() - 6.0 * u),
    );
    let response = ui.interact(btn, Id::unique("focus_settings_button"), Sense::click());
    let hot = response.hovered() || v.settings_open;
    painter.rect_filled(
        btn,
        0.0,
        if hot {
            UiColors::fade(c.accent, 0.22)
        } else {
            UiColors::fade(c.surface, 0.6)
        },
    );
    painter.rect_stroke(
        btn,
        0.0,
        Stroke::new(1.0, if hot { c.accent } else { c.grid }),
        egui::StrokeKind::Inside,
    );
    painter.text(
        btn.center(),
        Align2::CENTER_CENTER,
        label,
        font,
        if hot { c.primary } else { c.secondary },
    );
    response.clone().on_hover_text("Open settings (F1)");

    painter.text(
        Pos2::new(btn.min.x - 18.0 * u, mid_y),
        Align2::RIGHT_CENTER,
        v.zone_text,
        mono(12.0 * u),
        c.secondary,
    );
    response.clicked()
}

/// Paints the key-hint bar.
pub fn draw_hints(painter: &Painter, rect: Rect, colors: &UiColors, unit: f32) {
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, colors.grid),
    );
    let long = "F11 FULLSCREEN   F1 SETTINGS   P PROFILE   A ASCII   T TELEMETRY   H HINTS   F3 DIAGNOSTICS   ESC BACK   CTRL+Q QUIT";
    let short = "F11 FULLSCREEN   F1 SETTINGS   P PROFILE   ESC BACK";
    let font = mono(11.0 * unit);
    let fits = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), colors.secondary)
            .size()
            .x
            <= rect.width()
    };
    let text = if fits(long) { long } else { short };
    painter.text(
        Pos2::new(rect.center().x, rect.center().y + 2.0 * unit),
        Align2::CENTER_CENTER,
        text,
        font,
        colors.secondary,
    );
}
