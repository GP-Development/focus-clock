//! The CHRONOS dashboard: composes the background pass, panels, settings overlay and input handling.

use egui::{Context, Id, Key, LayerId, Modifiers, Order, Rect, Sense, Ui};
use focus_ascii::OrbitScene;
use focus_config::{AppConfig, Theme};
use focus_core::ClockSnapshot;
use focus_renderer::{EffectColors, EffectParams, Pass, paint_callback};

use crate::actions::{RenderInfo, UiAction};
use crate::layout::{self, Layout};
use crate::panels::clock::{self, ClockView};
use crate::panels::settings::{self, SettingsView};
use crate::panels::status::{self, StatusView};
use crate::panels::{ascii, telemetry};
use crate::style::{self, UiColors, mono};

/// Per-frame inputs from the shell.
#[derive(Debug, Clone, Copy)]
pub struct FrameContext<'a> {
    /// The clock reading for this frame.
    pub clock: &'a ClockSnapshot,
    /// Renderer diagnostics.
    pub render: &'a RenderInfo,
    /// Whether the window is currently fullscreen.
    pub fullscreen: bool,
}

/// Animation time is wrapped at 2^18 s (≈3 days) so it stays exactly representable in the shader's `f32`;
/// the wrap is a single imperceptible discontinuity every few days.
const ANIM_TIME_WRAP_S: f64 = 262_144.0;
/// Longest single time step added to animation time (protects against jumps after sleep/stall).
const MAX_ANIM_STEP_S: f64 = 0.25;

/// The dashboard state: configuration copy, theme, overlay flags and animation clock.
#[derive(Debug)]
pub struct Dashboard {
    config: AppConfig,
    theme: Theme,
    colors: UiColors,
    settings_open: bool,
    show_diagnostics: bool,
    notice: Option<String>,
    scene: OrbitScene,
    /// Purely visual clock (speed-scaled). Never used for timekeeping.
    anim_time: f64,
    last_input_time: Option<f64>,
    styled_unit: f32,
}

impl Dashboard {
    /// Creates the dashboard from a (validated) config and the resolved theme.
    #[must_use]
    pub fn new(config: AppConfig, theme: Theme, notice: Option<String>) -> Self {
        let colors = UiColors::from_palette(&theme.palette);
        Self {
            config,
            theme,
            colors,
            settings_open: false,
            show_diagnostics: false,
            notice,
            scene: OrbitScene::new(),
            anim_time: 0.0,
            last_input_time: None,
            styled_unit: 0.0,
        }
    }

    /// The current configuration (including edits made through the UI).
    #[must_use]
    pub fn config(&self) -> &AppConfig {
        &self.config
    }

    /// Mutable access for the shell (e.g. to record the actual fullscreen state).
    pub fn config_mut(&mut self) -> &mut AppConfig {
        &mut self.config
    }

    /// Theme background colour as normalised RGBA, for the window clear colour.
    #[must_use]
    pub fn clear_color(&self) -> [f32; 4] {
        self.colors.background.to_normalized_gamma_f32()
    }

    /// Whether the settings overlay is open.
    #[must_use]
    pub fn settings_open(&self) -> bool {
        self.settings_open
    }

    /// `true` when something on screen animates continuously and therefore needs regular repaints.
    #[must_use]
    pub fn is_animating(&self) -> bool {
        let e = &self.config.effects;
        e.animation_speed > 0.0 && (e.background || self.config.panels.ascii)
    }

    /// Paints one frame and returns the actions the shell must perform.
    pub fn show(&mut self, ui: &mut Ui, fc: &FrameContext<'_>) -> Vec<UiAction> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let layout = layout::compute(
            screen,
            self.config.panels.telemetry,
            self.config.panels.ascii,
            self.config.panels.hints,
        );
        self.sync_style(&ctx, layout.unit);
        self.advance_animation(&ctx);

        let mut actions = Vec::new();
        let before = self.config.clone();
        self.handle_keys(&ctx, fc, &mut actions);

        self.paint_background(ui, screen, fc);

        // Whole-screen click target, registered first so every widget above it takes priority.
        if ui
            .interact(screen, Id::unique("focus_background_click"), Sense::click())
            .double_clicked()
        {
            actions.push(UiAction::ToggleFullscreen);
        }

        self.paint_panels(ui, &layout, fc);

        if self.settings_open {
            let view = SettingsView {
                colors: &self.colors,
                unit: layout.unit,
                fullscreen: fc.fullscreen,
                notice: self.notice.as_deref(),
                max_height: screen.height() * 0.9,
            };
            let outcome = settings::show(&ctx, &mut self.config, &view);
            if outcome.close {
                self.settings_open = false;
            }
            if let Some(fs) = outcome.set_fullscreen {
                actions.push(UiAction::SetFullscreen(fs));
            }
        }

        if self.show_diagnostics {
            self.paint_diagnostics(ui, &layout, fc);
        }

        self.paint_overlay(&ctx, screen, fc);

        if self.config != before {
            actions.push(UiAction::ConfigChanged);
        }
        actions
    }

    // ---- internals ---------------------------------------------------------------------------

    fn sync_style(&mut self, ctx: &Context, unit: f32) {
        if (unit - self.styled_unit).abs() > 0.02 {
            style::apply(ctx, &self.colors, unit);
            self.styled_unit = unit;
        }
    }

    fn advance_animation(&mut self, ctx: &Context) {
        let now = ctx.input(|i| i.time);
        let dt = self
            .last_input_time
            .map_or(0.0, |last| (now - last).clamp(0.0, MAX_ANIM_STEP_S));
        self.last_input_time = Some(now);
        self.anim_time =
            (self.anim_time + dt * self.config.effects.animation_speed) % ANIM_TIME_WRAP_S;
    }

    fn handle_keys(&mut self, ctx: &Context, fc: &FrameContext<'_>, actions: &mut Vec<UiAction>) {
        let press = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));

        // Esc always works: close the overlay first, otherwise leave fullscreen.
        if press(Modifiers::NONE, Key::Escape) {
            if self.settings_open {
                self.settings_open = false;
            } else if fc.fullscreen {
                actions.push(UiAction::SetFullscreen(false));
            }
        }
        if press(Modifiers::COMMAND, Key::Q) {
            actions.push(UiAction::Quit);
        }
        if press(Modifiers::NONE, Key::F11) || press(Modifiers::ALT, Key::Enter) {
            actions.push(UiAction::ToggleFullscreen);
        }
        if press(Modifiers::NONE, Key::F1) {
            self.settings_open = !self.settings_open;
        }
        if press(Modifiers::NONE, Key::F3) {
            self.show_diagnostics = !self.show_diagnostics;
        }

        // Single-letter shortcuts are suppressed while a text field has focus (none exist yet).
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        if press(Modifiers::NONE, Key::S) {
            self.settings_open = !self.settings_open;
        }
        if press(Modifiers::NONE, Key::F) {
            actions.push(UiAction::ToggleFullscreen);
        }
        if press(Modifiers::NONE, Key::P) {
            self.config.performance.profile = self.config.performance.profile.next();
        }
        if press(Modifiers::NONE, Key::A) {
            self.config.panels.ascii = !self.config.panels.ascii;
        }
        if press(Modifiers::NONE, Key::T) {
            self.config.panels.telemetry = !self.config.panels.telemetry;
        }
        if press(Modifiers::NONE, Key::H) {
            self.config.panels.hints = !self.config.panels.hints;
        }
    }

    fn effect_params(&self, rect: Rect, ppp: f32, fc: &FrameContext<'_>) -> EffectParams {
        let e = &self.config.effects;
        let p = &self.theme.palette;
        let unit = |c: focus_config::Rgb| c.to_unit_rgb();
        EffectParams {
            size_px: [rect.width() * ppp, rect.height() * ppp],
            time_s: self.anim_time as f32,
            day_progress: fc.clock.day.fraction as f32,
            starfield: e.starfield as f32,
            grid: e.grid as f32,
            haze: e.haze as f32,
            scanlines: e.scanlines as f32,
            vignette: e.vignette as f32,
            glow: 1.0,
            flicker: e.flicker as f32,
            full_quality: fc.render.full_quality,
            colors: EffectColors {
                background: unit(p.background),
                grid: unit(p.grid),
                accent: unit(p.accent),
                secondary: unit(p.secondary),
                primary: unit(p.primary),
            },
        }
    }

    /// Pass 1: the opaque GPU background, painted before any UI shape (or a flat fill when disabled).
    fn paint_background(&self, ui: &Ui, screen: Rect, fc: &FrameContext<'_>) {
        let painter = ui.painter();
        if self.config.effects.background {
            let params = self.effect_params(screen, ui.ctx().pixels_per_point(), fc);
            painter.add(paint_callback(screen, Pass::Background, params));
        } else {
            painter.rect_filled(screen, 0.0, self.colors.background);
        }
    }

    /// Pass 2: scanlines/vignette/flicker over everything (including the settings window).
    fn paint_overlay(&self, ctx: &Context, screen: Rect, fc: &FrameContext<'_>) {
        let e = &self.config.effects;
        if e.scanlines <= 0.0 && e.vignette <= 0.0 && e.flicker <= 0.0 {
            return; // nothing to draw: skip the pass entirely
        }
        let params = self.effect_params(screen, ctx.pixels_per_point(), fc);
        ctx.layer_painter(LayerId::new(Order::Foreground, Id::unique("focus_overlay")))
            .add(paint_callback(screen, Pass::Overlay, params));
    }

    fn paint_panels(&mut self, ui: &mut Ui, l: &Layout, fc: &FrameContext<'_>) {
        let (c, u) = (self.colors, l.unit);
        let animating = self.is_animating();
        let zone_text = format!("{} · {}", fc.clock.zone_label, fc.clock.offset_label);

        let clicked = status::draw_status(
            ui,
            l.status,
            &StatusView {
                theme_name: &self.theme.name,
                zone_text: &zone_text,
                settings_open: self.settings_open,
                colors: &c,
                unit: u,
            },
        );
        if clicked {
            self.settings_open = !self.settings_open;
        }
        if let Some(h) = l.hints {
            status::draw_hints(ui.painter(), h, &c, u);
        }

        let painter = ui.painter().clone();
        clock::draw(
            &painter,
            l.center,
            &ClockView {
                clock: fc.clock,
                config: &self.config.clock,
                colors: &c,
                unit: u,
                animating,
            },
        );
        if let Some(r) = l.left {
            telemetry::draw(
                &painter,
                r,
                &telemetry::TelemetryView {
                    clock: fc.clock,
                    render: fc.render,
                    profile: self.config.performance.profile,
                    colors: &c,
                    unit: u,
                },
            );
        }
        if let Some(r) = l.right {
            ascii::draw(
                &painter,
                r,
                &ascii::AsciiView {
                    scene: &self.scene,
                    time_s: self.anim_time as f32,
                    day_fraction: fc.clock.day.fraction,
                    colors: &c,
                    unit: u,
                },
            );
        }
    }

    fn paint_diagnostics(&self, ui: &Ui, l: &Layout, fc: &FrameContext<'_>) {
        let (c, u) = (self.colors, l.unit);
        let r = fc.render;
        let lines = [
            format!(
                "FPS {:>6.1}   FRAME {:>6.2} ms   TARGET {:>5.0} FPS",
                r.fps, r.frame_ms, r.target_fps
            ),
            format!(
                "PROFILE {}   QUALITY {}",
                self.config.performance.profile.label(),
                if r.full_quality { "FULL" } else { "REDUCED" }
            ),
            format!("{} · {}", r.backend.to_uppercase(), r.adapter),
            format!(
                "ANIM {:.1}s   SETTINGS {}",
                self.anim_time,
                if self.settings_open { "OPEN" } else { "CLOSED" }
            ),
        ];
        let font = mono(12.0 * u);
        let pad = 8.0 * u;
        let width = lines
            .iter()
            .map(|s| {
                ui.painter()
                    .layout_no_wrap(s.clone(), font.clone(), c.primary)
                    .size()
                    .x
            })
            .fold(0.0_f32, f32::max);
        let rect = Rect::from_min_size(
            egui::pos2(l.center.min.x + 6.0 * u, l.center.min.y + 6.0 * u),
            egui::vec2(width + pad * 2.0, lines.len() as f32 * 16.0 * u + pad * 2.0),
        );
        let painter = ui.painter();
        painter.rect_filled(rect, 0.0, UiColors::fade(c.background, 0.85));
        painter.rect_stroke(
            rect,
            0.0,
            egui::Stroke::new(1.0, c.warning),
            egui::StrokeKind::Inside,
        );
        for (i, line) in lines.iter().enumerate() {
            painter.text(
                egui::pos2(rect.min.x + pad, rect.min.y + pad + i as f32 * 16.0 * u),
                egui::Align2::LEFT_TOP,
                line,
                font.clone(),
                if i == 0 { c.warning } else { c.secondary },
            );
        }
    }
}
