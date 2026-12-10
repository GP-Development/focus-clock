//! The settings overlay. Edits a working copy of [`AppConfig`]; the caller decides what to persist.

use egui::{
    Align2, Color32, Context, Frame, Id, Order, RichText, ScrollArea, Slider, Stroke, vec2,
};
use focus_config::{AppConfig, HourFormat, PerformanceProfile, RampChoice, Theme};

use crate::style::{UiColors, bold, mono};

/// What happened while showing the overlay this frame.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct SettingsOutcome {
    /// The user asked to close the overlay.
    pub close: bool,
    /// Some value in the config changed.
    pub changed: bool,
    /// The user changed the fullscreen checkbox to this value.
    pub set_fullscreen: Option<bool>,
    /// The user asked to edit the Clock-page layout.
    pub edit_layout: bool,
}

/// Inputs for [`show`].
#[derive(Debug)]
pub struct SettingsView<'a> {
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
    /// Whether the window is currently fullscreen.
    pub fullscreen: bool,
    /// Notice about config recovery (shown in the warning colour), if any.
    pub notice: Option<&'a str>,
    /// Problems found while loading user themes (shown in the warning colour).
    pub theme_notices: &'a [String],
    /// Every available theme.
    pub themes: &'a [Theme],
    /// Whether a saved (custom) Clock-page layout is active.
    pub layout_custom: bool,
    /// Maximum window height in points.
    pub max_height: f32,
}

fn section(ui: &mut egui::Ui, title: &str, colors: &UiColors, unit: f32) {
    ui.add_space(6.0 * unit);
    ui.label(
        RichText::new(format!("▌{title}"))
            .font(bold(12.0 * unit))
            .color(colors.accent),
    );
    let y = ui.cursor().min.y;
    let r = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [egui::pos2(r.min.x, y), egui::pos2(r.max.x, y)],
        Stroke::new(1.0, UiColors::fade(colors.grid, 0.9)),
    );
    ui.add_space(6.0 * unit);
}

fn slider(
    ui: &mut egui::Ui,
    label: &str,
    value: &mut f64,
    range: std::ops::RangeInclusive<f64>,
    changed: &mut bool,
) {
    ui.label(label);
    *changed |= ui
        .add(
            Slider::new(value, range)
                .fixed_decimals(2)
                .trailing_fill(true),
        )
        .changed();
    ui.end_row();
}

fn check(ui: &mut egui::Ui, label: &str, value: &mut bool, changed: &mut bool) {
    ui.label(label);
    *changed |= ui.checkbox(value, "").changed();
    ui.end_row();
}

/// Shows the overlay window. Returns what the user did.
pub fn show(ctx: &Context, config: &mut AppConfig, v: &SettingsView<'_>) -> SettingsOutcome {
    let (c, u) = (v.colors, v.unit);
    let mut out = SettingsOutcome::default();

    // Dimming scrim behind the window.
    ctx.layer_painter(egui::LayerId::new(
        Order::Middle,
        Id::unique("focus_settings_scrim"),
    ))
    .rect_filled(ctx.content_rect(), 0.0, Color32::from_black_alpha(150));

    let frame = Frame::new()
        .fill(UiColors::mix(c.background, c.surface, 0.9))
        .stroke(Stroke::new(1.0, c.accent))
        .inner_margin(egui::Margin::same((18.0 * u) as i8));

    egui::Window::new("SETTINGS")
        .id(Id::unique("focus_settings_window"))
        .title_bar(false)
        .collapsible(false)
        .resizable(false)
        .frame(frame)
        .anchor(Align2::CENTER_CENTER, vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.set_width(520.0 * u);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("▌SETTINGS")
                        .font(bold(18.0 * u))
                        .color(c.primary),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(
                        RichText::new("ESC TO CLOSE")
                            .font(mono(11.0 * u))
                            .color(c.secondary),
                    );
                });
            });
            if let Some(n) = v.notice {
                ui.add_space(4.0 * u);
                ui.label(RichText::new(n).font(mono(12.0 * u)).color(c.warning));
            }
            for n in v.theme_notices.iter().take(4) {
                ui.label(
                    RichText::new(format!("THEME: {n}"))
                        .font(mono(11.0 * u))
                        .color(c.warning),
                );
            }

            ScrollArea::vertical()
                .max_height((v.max_height - 120.0 * u).max(160.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    let mut changed = false;

                    // The slider rail is painted with `inactive.bg_fill`, which the
                    // theme sets close to the background; give it a visible track.
                    {
                        let w = &mut ui.visuals_mut().widgets;
                        w.inactive.bg_fill = c.grid;
                        w.hovered.bg_fill = UiColors::mix(c.grid, c.secondary, 0.4);
                        w.active.bg_fill = UiColors::mix(c.grid, c.accent, 0.4);
                        ui.visuals_mut().selection.bg_fill = UiColors::mix(c.grid, c.accent, 0.55);
                    }

                    section(ui, "DISPLAY", c, u);
                    egui::Grid::new("settings_display")
                        .num_columns(2)
                        .spacing([24.0 * u, 8.0 * u])
                        .show(ui, |ui| {
                            let mut fs = v.fullscreen;
                            ui.label("Fullscreen (F11)");
                            if ui.checkbox(&mut fs, "").changed() {
                                out.set_fullscreen = Some(fs);
                            }
                            ui.end_row();
                            slider(
                                ui,
                                "Hide cursor after (s, 0 = never)",
                                &mut config.display.hide_cursor_after_secs,
                                0.0..=30.0,
                                &mut changed,
                            );
                        });

                    section(ui, "CLOCK", c, u);
                    egui::Grid::new("settings_clock")
                        .num_columns(2)
                        .spacing([24.0 * u, 8.0 * u])
                        .show(ui, |ui| {
                            ui.label("Hour format");
                            ui.horizontal(|ui| {
                                changed |= ui
                                    .selectable_value(
                                        &mut config.clock.hour_format,
                                        HourFormat::H24,
                                        "24H",
                                    )
                                    .changed();
                                changed |= ui
                                    .selectable_value(
                                        &mut config.clock.hour_format,
                                        HourFormat::H12,
                                        "12H",
                                    )
                                    .changed();
                            });
                            ui.end_row();
                            check(
                                ui,
                                "Show seconds",
                                &mut config.clock.show_seconds,
                                &mut changed,
                            );
                            check(
                                ui,
                                "Show milliseconds",
                                &mut config.clock.show_millis,
                                &mut changed,
                            );
                        });

                    section(ui, "THEME (C)", c, u);
                    ui.horizontal_wrapped(|ui| {
                        for t in v.themes {
                            changed |= ui
                                .selectable_value(&mut config.theme, t.id.clone(), &t.name)
                                .changed();
                        }
                    });
                    ui.label(
                        RichText::new(
                            "Your own themes: .toml files in the \"themes\" folder next to config.toml (reloaded live).",
                        )
                        .font(mono(11.0 * u))
                        .color(c.secondary),
                    );

                    section(ui, "PERFORMANCE PROFILE (P)", c, u);
                    ui.horizontal_wrapped(|ui| {
                        for p in PerformanceProfile::ALL {
                            changed |= ui
                                .selectable_value(&mut config.performance.profile, p, p.label())
                                .changed();
                        }
                    });
                    ui.label(
                        RichText::new(profile_hint(config.performance.profile))
                            .font(mono(11.0 * u))
                            .color(c.secondary),
                    );

                    section(ui, "EFFECTS", c, u);
                    egui::Grid::new("settings_fx")
                        .num_columns(2)
                        .spacing([24.0 * u, 8.0 * u])
                        .show(ui, |ui| {
                            check(
                                ui,
                                "GPU background",
                                &mut config.effects.background,
                                &mut changed,
                            );
                            let e = &mut config.effects;
                            slider(ui, "Starfield", &mut e.starfield, 0.0..=1.0, &mut changed);
                            slider(ui, "Grid", &mut e.grid, 0.0..=1.0, &mut changed);
                            slider(ui, "Haze", &mut e.haze, 0.0..=1.0, &mut changed);
                            slider(ui, "Scanlines", &mut e.scanlines, 0.0..=1.0, &mut changed);
                            slider(ui, "Vignette", &mut e.vignette, 0.0..=1.0, &mut changed);
                            slider(ui, "Flicker", &mut e.flicker, 0.0..=1.0, &mut changed);
                            slider(
                                ui,
                                "Animation speed",
                                &mut e.animation_speed,
                                0.0..=4.0,
                                &mut changed,
                            );
                        });

                    section(ui, "POST-PROCESSING", c, u);
                    ui.label(
                        egui::RichText::new(
                            "Bloom, CRT curvature and grading of the whole frame. Costs extra GPU time; \
                             not used by the Ambient profile.",
                        )
                        .color(c.secondary),
                    );
                    egui::Grid::new("settings_post")
                        .num_columns(2)
                        .spacing([24.0 * u, 8.0 * u])
                        .show(ui, |ui| {
                            check(
                                ui,
                                "Enable post-processing",
                                &mut config.post.enabled,
                                &mut changed,
                            );
                            let p = &mut config.post;
                            slider(ui, "Bloom", &mut p.bloom, 0.0..=1.0, &mut changed);
                            slider(ui, "CRT curvature", &mut p.curvature, 0.0..=1.0, &mut changed);
                            slider(ui, "Aberration", &mut p.aberration, 0.0..=1.0, &mut changed);
                            slider(ui, "Saturation", &mut p.saturation, 0.0..=2.0, &mut changed);
                            slider(ui, "Contrast", &mut p.contrast, 0.5..=1.5, &mut changed);
                            slider(ui, "Brightness", &mut p.brightness, 0.5..=1.5, &mut changed);
                            check(
                                ui,
                                "Page transitions",
                                &mut p.transitions,
                                &mut changed,
                            );
                        });

                    section(ui, "PANELS", c, u);
                    egui::Grid::new("settings_panels")
                        .num_columns(2)
                        .spacing([24.0 * u, 8.0 * u])
                        .show(ui, |ui| {
                            check(
                                ui,
                                "ASCII panel (A)",
                                &mut config.panels.ascii,
                                &mut changed,
                            );
                            check(
                                ui,
                                "Telemetry panel (T)",
                                &mut config.panels.telemetry,
                                &mut changed,
                            );
                            check(ui, "Key hints (H)", &mut config.panels.hints, &mut changed);
                        });

                    section(ui, "ASCII PALETTE", c, u);
                    ui.horizontal_wrapped(|ui| {
                        for r in RampChoice::ALL {
                            changed |= ui
                                .selectable_value(&mut config.ascii.ramp, r, r.label())
                                .changed();
                        }
                    });

                    section(ui, "LAYOUT (L ON THE CLOCK PAGE)", c, u);
                    ui.horizontal(|ui| {
                        ui.label(if v.layout_custom {
                            "Custom layout"
                        } else {
                            "Automatic layout"
                        });
                        if ui.button("EDIT LAYOUT").clicked() {
                            out.edit_layout = true;
                        }
                        if ui
                            .add_enabled(v.layout_custom, egui::Button::new("RESET LAYOUT"))
                            .clicked()
                        {
                            config.layout.reset();
                            changed = true;
                        }
                    });

                    ui.add_space(10.0 * u);
                    ui.horizontal(|ui| {
                        if ui.button("RESET TO DEFAULTS").clicked() {
                            let keep_fullscreen = v.fullscreen;
                            *config = AppConfig::default();
                            config.display.fullscreen = keep_fullscreen;
                            changed = true;
                        }
                        if ui.button("CLOSE").clicked() {
                            out.close = true;
                        }
                    });
                    out.changed |= changed;
                });
        });
    out
}

fn profile_hint(p: PerformanceProfile) -> &'static str {
    match p {
        PerformanceProfile::Ambient => {
            "~15 FPS, reduced effects. Lowest power; ideal for an always-on display."
        }
        PerformanceProfile::Standard => "60 FPS, full effects.",
        PerformanceProfile::HighRefresh => "Up to 120 FPS (limited by your display), full effects.",
        PerformanceProfile::Dynamic => {
            "60 FPS while you interact, ~15 FPS when idle; steps down if frames are missed."
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_profile_has_a_hint() {
        for p in PerformanceProfile::ALL {
            assert!(!profile_hint(p).is_empty());
        }
    }
}
