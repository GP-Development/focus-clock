//! The CHRONOS dashboard: composes the background pass, panels, settings overlay and input handling.

use egui::{Context, Id, Key, LayerId, Modifiers, Order, Rect, Sense, Ui};
use focus_ascii::OrbitScene;
use focus_config::{AppConfig, Theme};
use focus_core::{
    ClockSnapshot, FocusCommand, FocusPhase, FocusStats, FocusStatus, FocusView, StopwatchView,
    TimerCommand, TimerStatus, TimerView, WorldRow,
};
use focus_renderer::{EffectColors, EffectParams, Pass, paint_callback};

use crate::actions::{RenderInfo, UiAction};
use crate::fmt;
use crate::layout::{self, Layout};
use crate::page::Page;
use crate::panels::clock::{self, ClockView};
use crate::panels::focus::{self as focus_panel, FocusPanelView};
use crate::panels::settings::{self, SettingsView};
use crate::panels::status::{self, StatusView};
use crate::panels::stopwatch::{self as sw_panel, StopwatchPanelView};
use crate::panels::timers::{self as timers_panel, TimersState, TimersView};
use crate::panels::world::{self as world_panel, WorldView};
use crate::panels::{ascii, telemetry};
use crate::style::{self, UiColors, bold, mono};

/// Per-frame inputs from the shell.
#[derive(Debug, Clone, Copy)]
pub struct FrameContext<'a> {
    /// The clock reading for this frame.
    pub clock: &'a ClockSnapshot,
    /// Renderer diagnostics.
    pub render: &'a RenderInfo,
    /// Whether the window is currently fullscreen.
    pub fullscreen: bool,
    /// Timer states for this frame.
    pub timers: &'a [TimerView],
    /// Stopwatch reading for this frame.
    pub stopwatch: &'a StopwatchView,
    /// World-clock rows (only filled while [`Dashboard::page`] is [`Page::World`]).
    pub world: &'a [WorldRow],
    /// Focus-mode engine state for this frame.
    pub focus: &'a FocusView,
    /// Focus statistics (only filled while [`Dashboard::page`] is [`Page::Focus`]; default otherwise).
    pub focus_stats: &'a FocusStats,
}

/// How long a transient message stays on screen.
const FLASH_SECS: f64 = 4.0;
/// Pulse rate of the "timer elapsed" banner (cycles per second).
const ALERT_HZ: f64 = 1.2;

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
    page: Page,
    timers_ui: TimersState,
    pending_flash: Option<String>,
    flash: Option<(String, f64)>,
    alerting: bool,
    zen: bool,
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
            page: Page::default(),
            timers_ui: TimersState::default(),
            pending_flash: None,
            flash: None,
            alerting: false,
            zen: false,
        }
    }

    /// The page currently shown.
    #[must_use]
    pub fn page(&self) -> Page {
        self.page
    }

    /// Whether the distraction-free focus view is showing.
    #[must_use]
    pub fn zen(&self) -> bool {
        self.zen && self.page == Page::Focus
    }

    /// Shows `message` briefly at the bottom of the screen (used by the shell to report refused commands and
    /// detected clock changes).
    pub fn flash(&mut self, message: impl Into<String>) {
        self.pending_flash = Some(message.into());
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
        e.animation_speed > 0.0 && (e.background || self.config.panels.ascii || self.alerting)
    }

    /// `0..=1` pulse for alerts; constant `1.0` when animation is switched off (reduced motion).
    fn pulse(&self, ctx: &Context) -> f32 {
        if self.config.effects.animation_speed <= 0.0 {
            return 1.0;
        }
        let t = ctx.input(|i| i.time);
        (0.5 + 0.5 * (t * std::f64::consts::TAU * ALERT_HZ).sin()) as f32
    }

    /// Paints one frame and returns the actions the shell must perform.
    pub fn show(&mut self, ui: &mut Ui, fc: &FrameContext<'_>) -> Vec<UiAction> {
        let ctx = ui.ctx().clone();
        let screen = ui.max_rect();
        let zen = self.zen();
        let layout = if zen {
            // Distraction-free: no side columns, no key hints (the status bar is simply not painted).
            layout::compute(screen, false, false, false)
        } else {
            layout::compute(
                screen,
                self.config.panels.telemetry,
                self.config.panels.ascii,
                self.config.panels.hints,
            )
        };
        self.sync_style(&ctx, layout.unit);
        self.advance_animation(&ctx);
        self.alerting = timers_alerting(fc) || fc.focus.status == FocusStatus::Waiting;
        let now = ctx.input(|i| i.time);
        if let Some(msg) = self.pending_flash.take() {
            self.flash = Some((msg, now + FLASH_SECS));
        }
        if self.flash.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.flash = None;
        }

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

        self.paint_panels(ui, &layout, fc, &mut actions);
        self.paint_alert_and_flash(ui, &layout, fc, &mut actions);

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

    /// Whether keystrokes belong to a text field (or a settings widget) rather than to the dashboard shortcuts.
    fn typing(&self, ctx: &Context) -> bool {
        ctx.text_edit_focused() || (self.settings_open && ctx.egui_wants_keyboard_input())
    }

    fn handle_keys(&mut self, ctx: &Context, fc: &FrameContext<'_>, actions: &mut Vec<UiAction>) {
        let press = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));
        let typing = self.typing(ctx);
        // egui moves keyboard focus onto buttons with Tab/arrow keys. The dashboard is driven by its own shortcuts
        // (and buttons are mouse-driven), so outside text fields focus is dropped: otherwise a focused button would
        // swallow the arrow keys and turn Space/Enter into clicks.
        if !typing {
            ctx.memory_mut(|m| {
                if let Some(id) = m.focused() {
                    m.surrender_focus(id);
                }
            });
        }

        // Esc always works. While typing it just leaves the text field; otherwise it closes the overlay, then
        // leaves fullscreen.
        if press(Modifiers::NONE, Key::Escape) {
            if typing {
                ctx.memory_mut(|m| {
                    if let Some(id) = m.focused() {
                        m.surrender_focus(id);
                    }
                });
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.zen() {
                self.zen = false;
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

        // Single-letter shortcuts are suppressed while a text field has focus.
        if typing {
            return;
        }
        if press(Modifiers::NONE, Key::Tab) {
            self.page = self.page.next();
            self.zen = false;
        }
        if press(Modifiers::SHIFT, Key::Tab) {
            self.page = self.page.prev();
            self.zen = false;
        }
        // Enter dismisses elapsed-timer alerts from any page; otherwise it starts a waiting focus phase.
        if press(Modifiers::NONE, Key::Enter) {
            if timers_alerting(fc) {
                actions.push(UiAction::Timer(TimerCommand::AcknowledgeAll));
            } else if fc.focus.status == FocusStatus::Waiting {
                actions.push(UiAction::Focus(FocusCommand::Toggle));
            }
        }
        match self.page {
            Page::Timers => {
                let acts = timers_panel::handle_keys(
                    ctx,
                    &mut self.timers_ui,
                    fc.timers,
                    &self.config.timers.presets,
                );
                actions.extend(acts);
            }
            Page::Stopwatch => actions.extend(sw_panel::handle_keys(ctx)),
            Page::Focus => {
                let out = focus_panel::handle_keys(ctx);
                actions.extend(out.actions);
                if out.toggle_zen {
                    self.zen = !self.zen;
                }
            }
            Page::Clock | Page::World => {}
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

    fn paint_panels(
        &mut self,
        ui: &mut Ui,
        l: &Layout,
        fc: &FrameContext<'_>,
        actions: &mut Vec<UiAction>,
    ) {
        let (c, u) = (self.colors, l.unit);
        let animating = self.is_animating();
        let zone_text = format!("{} · {}", fc.clock.zone_label, fc.clock.offset_label);

        let zen = self.zen();
        if !zen {
            let clicked = status::draw_status(
                ui,
                l.status,
                &StatusView {
                    theme_name: &self.theme.name,
                    zone_text: &zone_text,
                    settings_open: self.settings_open,
                    page: self.page,
                    colors: &c,
                    unit: u,
                },
            );
            if let Some(page) = clicked.page {
                self.page = page;
            }
            if clicked.settings {
                self.settings_open = !self.settings_open;
            }
        }
        if let Some(h) = l.hints {
            status::draw_hints(ui.painter(), h, self.page, &c, u);
        }

        let painter = ui.painter().clone();
        let pulse = self.pulse(ui.ctx());
        match self.page {
            Page::Clock => {
                let ticker = ticker_text(fc);
                let mut area = l.center;
                if let Some(text) = &ticker {
                    area.max.y = (area.max.y - 34.0 * u).max(area.min.y);
                    let strip = Rect::from_min_max(
                        egui::pos2(l.center.min.x, area.max.y + 4.0 * u),
                        l.center.max,
                    );
                    painter.text(
                        strip.center(),
                        egui::Align2::CENTER_CENTER,
                        text,
                        mono(14.0 * u),
                        c.accent,
                    );
                }
                clock::draw(
                    &painter,
                    area,
                    &ClockView {
                        clock: fc.clock,
                        config: &self.config.clock,
                        colors: &c,
                        unit: u,
                        animating,
                    },
                );
            }
            Page::Timers => {
                let acts = timers_panel::draw(
                    ui,
                    l.center,
                    &mut self.timers_ui,
                    &TimersView {
                        timers: fc.timers,
                        presets: &self.config.timers.presets,
                        colors: &c,
                        unit: u,
                        pulse,
                    },
                );
                actions.extend(acts);
            }
            Page::Focus => {
                let out = focus_panel::draw(
                    ui,
                    l.center,
                    &FocusPanelView {
                        view: fc.focus,
                        stats: fc.focus_stats,
                        colors: &c,
                        unit: u,
                        pulse,
                        zen,
                    },
                );
                actions.extend(out.actions);
                if out.toggle_zen {
                    self.zen = !self.zen;
                }
            }
            Page::Stopwatch => {
                let acts = sw_panel::draw(
                    ui,
                    l.center,
                    &StopwatchPanelView {
                        view: fc.stopwatch,
                        colors: &c,
                        unit: u,
                    },
                );
                actions.extend(acts);
            }
            Page::World => world_panel::draw(
                ui,
                l.center,
                &WorldView {
                    rows: fc.world,
                    home_label: &fc.clock.zone_label,
                    colors: &c,
                    unit: u,
                    seconds: self.config.clock.show_seconds,
                },
            ),
        }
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

    /// The elapsed-timer banner (any page) and the transient message line.
    fn paint_alert_and_flash(
        &self,
        ui: &Ui,
        l: &Layout,
        fc: &FrameContext<'_>,
        actions: &mut Vec<UiAction>,
    ) {
        let (c, u) = (self.colors, l.unit);
        let elapsed: Vec<&TimerView> = fc
            .timers
            .iter()
            .filter(|t| matches!(t.status, TimerStatus::Elapsed { .. }))
            .collect();
        // One banner at a time: elapsed timers first, then a finished focus phase awaiting the user.
        let banner: Option<(String, UiAction)> = if let Some(first) = elapsed.first() {
            let missed = matches!(first.status, TimerStatus::Elapsed { missed: true });
            let more = elapsed.len() - 1;
            Some((
                format!(
                    "▶ {} {}{}   ·   ENTER OR CLICK TO DISMISS",
                    first.name,
                    if missed {
                        "ELAPSED WHILE AWAY"
                    } else {
                        "ELAPSED"
                    },
                    if more > 0 {
                        format!("  (+{more} MORE)")
                    } else {
                        String::new()
                    },
                ),
                UiAction::Timer(TimerCommand::AcknowledgeAll),
            ))
        } else if fc.focus.status == FocusStatus::Waiting && self.page != Page::Focus {
            // (On the focus page itself the headline and sub-line already say this; a banner would cover them.)
            let done = if fc.focus.next == FocusPhase::Focus {
                "BREAK OVER"
            } else {
                "FOCUS COMPLETE"
            };
            Some((
                format!(
                    "▶ {done}   ·   ENTER OR CLICK TO START {}",
                    fc.focus.next.label()
                ),
                UiAction::Focus(FocusCommand::Toggle),
            ))
        } else {
            None
        };
        if let Some((text, action)) = banner {
            let pulse = self.pulse(ui.ctx());
            let w = (ui
                .painter()
                .layout_no_wrap(text.clone(), bold(16.0 * u), c.primary)
                .size()
                .x
                + 48.0 * u)
                .min(l.status.width());
            let rect = Rect::from_center_size(
                egui::pos2(l.status.center().x, l.status.max.y + 40.0 * u),
                egui::vec2(w, 44.0 * u),
            );
            let click = ui.interact(rect, Id::unique("focus_alert_banner"), Sense::click());
            let painter = ui.painter();
            painter.rect_filled(
                rect,
                0.0,
                UiColors::fade(
                    UiColors::mix(c.background, c.warning, 0.35 + 0.4 * pulse),
                    0.96,
                ),
            );
            painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(2.0, UiColors::mix(c.warning, c.primary, pulse * 0.5)),
                egui::StrokeKind::Inside,
            );
            painter.text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                text,
                bold(16.0 * u),
                c.primary,
            );
            if click.clicked() {
                actions.push(action);
            }
        }
        if let Some((msg, _)) = &self.flash {
            let y = l.hints.map_or(l.center.max.y, |h| h.min.y) - 8.0 * u;
            ui.painter().text(
                egui::pos2(l.center.center().x, y),
                egui::Align2::CENTER_BOTTOM,
                msg,
                bold(13.0 * u),
                c.warning,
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

/// Whether any timer has elapsed and awaits dismissal.
fn timers_alerting(fc: &FrameContext<'_>) -> bool {
    fc.timers
        .iter()
        .any(|t| matches!(t.status, TimerStatus::Elapsed { .. }))
}

/// One-line summary of active timers and the stopwatch for the clock page, e.g. `TEA 02:31 · SW 00:12.4`.
/// Shows the three soonest running timers, then paused ones, then the stopwatch if it has a reading.
fn ticker_text(fc: &FrameContext<'_>) -> Option<String> {
    let mut active: Vec<&TimerView> = fc
        .timers
        .iter()
        .filter(|t| matches!(t.status, TimerStatus::Running | TimerStatus::Paused))
        .collect();
    active.sort_by_key(|t| (t.status != TimerStatus::Running, t.remaining));
    let mut parts: Vec<String> = active
        .iter()
        .take(3)
        .map(|t| {
            let mark = if t.status == TimerStatus::Paused {
                " ‖"
            } else {
                ""
            };
            format!("{} {}{mark}", t.name, fmt::countdown(t.remaining))
        })
        .collect();
    if active.len() > 3 {
        parts.push(format!("+{}", active.len() - 3));
    }
    if fc.stopwatch.running || fc.stopwatch.paused {
        parts.push(format!("SW {}", fmt::hms(fc.stopwatch.elapsed)));
    }
    if let Some(f) = focus_ticker(fc.focus) {
        parts.insert(0, f);
    }
    (!parts.is_empty()).then(|| parts.join("  ·  "))
}

/// Focus-mode part of the clock-page ticker: `FOCUS 18:23 2/4`, `SHORT BREAK 03:10 ‖`, `FOCUS DONE`.
fn focus_ticker(f: &FocusView) -> Option<String> {
    match (f.status, f.phase) {
        (FocusStatus::Running | FocusStatus::Paused, Some(p)) => Some(format!(
            "{} {}{}{}",
            p.label(),
            fmt::countdown(f.remaining),
            if p == FocusPhase::Focus {
                format!(" {}/{}", f.cycle_position, f.cycle_len)
            } else {
                String::new()
            },
            if f.status == FocusStatus::Paused {
                " ‖"
            } else {
                ""
            },
        )),
        (FocusStatus::Waiting, _) => Some(if f.next == FocusPhase::Focus {
            "BREAK OVER".to_owned()
        } else {
            "FOCUS DONE".to_owned()
        }),
        _ => None,
    }
}
