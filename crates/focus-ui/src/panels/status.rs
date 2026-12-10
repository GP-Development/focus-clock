//! Top status bar and bottom key-hint bar.

use egui::{Align2, Id, Painter, Pos2, Rect, Sense, Stroke, Ui, vec2};

use crate::page::Page;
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
    /// The page being shown (highlights its tab).
    pub page: Page,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

/// What the user clicked in the status bar this frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct StatusClicks {
    /// The settings button.
    pub settings: bool,
    /// A page tab.
    pub page: Option<Page>,
}

/// Paints the status bar (title, page tabs, zone, settings button) and reports clicks.
pub fn draw_status(ui: &Ui, rect: Rect, v: &StatusView<'_>) -> StatusClicks {
    let mut clicks = StatusClicks::default();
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
    let theme_text = format!("▪ {}", v.theme_name);
    let theme_w = painter
        .layout_no_wrap(theme_text.clone(), mono(12.0 * u), c.accent)
        .size()
        .x;
    // Tabs need ~4 × 100 pt; drop the theme name first when the bar is narrow.
    let tabs_w = Page::ALL.len() as f32 * 104.0 * u;
    let room_after_title = rect.width() - title_w - 260.0 * u - 14.0 * u;
    let show_theme = room_after_title > tabs_w + theme_w + 30.0 * u;
    if show_theme {
        painter.text(
            Pos2::new(rect.min.x + title_w + 14.0 * u, mid_y),
            Align2::LEFT_CENTER,
            theme_text,
            mono(12.0 * u),
            c.accent,
        );
    }
    if room_after_title > tabs_w {
        let mut x = rect.min.x
            + title_w
            + 14.0 * u
            + if show_theme {
                theme_w + 24.0 * u
            } else {
                10.0 * u
            };
        for page in Page::ALL {
            let label = page.label();
            let w = painter
                .layout_no_wrap(label.to_owned(), bold(11.0 * u), c.primary)
                .size()
                .x
                + 18.0 * u;
            let tab = Rect::from_min_size(
                Pos2::new(x, rect.min.y + 3.0 * u),
                vec2(w, rect.height() - 6.0 * u),
            );
            let resp = ui.interact(tab, Id::unique(("focus_tab", label)), Sense::click());
            let active = v.page == page;
            if active || resp.hovered() {
                painter.rect_filled(
                    tab,
                    0.0,
                    UiColors::fade(c.accent, if active { 0.2 } else { 0.1 }),
                );
            }
            if active {
                painter.line_segment(
                    [tab.left_bottom(), tab.right_bottom()],
                    Stroke::new(2.0, c.accent),
                );
            }
            painter.text(
                tab.center(),
                Align2::CENTER_CENTER,
                label,
                bold(11.0 * u),
                if active { c.primary } else { c.secondary },
            );
            if resp.clicked() {
                clicks.page = Some(page);
            }
            x += w + 4.0 * u;
        }
    }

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
    clicks.settings = response.clicked();
    clicks
}

/// Paints the key-hint bar shown while the layout editor is active.
pub fn draw_edit_hints(painter: &Painter, rect: Rect, colors: &UiColors, unit: f32) {
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, colors.accent),
    );
    let long = "LAYOUT EDIT   DRAG TO MOVE   DRAG CORNER TO RESIZE   1/2/3 SELECT   ARROWS MOVE   SHIFT+ARROWS RESIZE   R RESET   L OR ESC DONE";
    let short = "LAYOUT EDIT   DRAG / ARROWS   SHIFT RESIZE   R RESET   ESC DONE";
    let font = mono(11.0 * unit);
    let fits = |s: &str| {
        painter
            .layout_no_wrap(s.to_owned(), font.clone(), colors.accent)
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
        colors.accent,
    );
}

/// Paints the key-hint bar.
pub fn draw_hints(painter: &Painter, rect: Rect, page: Page, colors: &UiColors, unit: f32) {
    painter.line_segment(
        [rect.left_top(), rect.right_top()],
        Stroke::new(1.0, colors.grid),
    );
    let page_keys = match page {
        Page::Clock => "L EDIT LAYOUT   ",
        Page::Timers => {
            "↑↓ SELECT   SPACE START/PAUSE   R RESET   DEL REMOVE   N NEW   1-9 PRESET   "
        }
        Page::Stopwatch => "SPACE START/PAUSE   L LAP   R RESET   ",
        Page::Focus => "SPACE START/PAUSE   N SKIP   R STOP   Z ZEN VIEW   ",
        Page::Stars => "DRAG LOOK   WHEEL ZOOM   1-6 SCALE   / SEARCH   [ ] TIME   SPACE PAUSE   ",
        Page::World | Page::Sky => "",
    };
    let long = format!(
        "TAB PAGE   {page_keys}F11 FULLSCREEN   F1 SETTINGS   P PROFILE   C THEME   A ASCII   T TELEMETRY   H HINTS   F3 DIAGNOSTICS   ESC BACK   CTRL+Q QUIT"
    );
    let medium = format!("TAB PAGE   {page_keys}F1 SETTINGS   F11 FULLSCREEN   ESC BACK");
    let short = "TAB PAGE   F1 SETTINGS   F11 FULLSCREEN   ESC BACK".to_owned();
    let font = mono(11.0 * unit);
    let fits = |s: &String| {
        painter
            .layout_no_wrap(s.clone(), font.clone(), colors.secondary)
            .size()
            .x
            <= rect.width()
    };
    let text = [long, medium, short.clone()]
        .into_iter()
        .find(|t| fits(t))
        .unwrap_or(short);
    painter.text(
        Pos2::new(rect.center().x, rect.center().y + 2.0 * unit),
        Align2::CENTER_CENTER,
        text,
        font,
        colors.secondary,
    );
}
