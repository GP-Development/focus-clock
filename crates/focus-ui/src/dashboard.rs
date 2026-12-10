//! The CHRONOS dashboard: composes the background pass, panels, settings overlay and input handling.

use egui::{Context, Id, Key, LayerId, Modifiers, Order, Rect, Sense, Ui};
use focus_ascii::{OrbitScene, Ramp};
use focus_config::{AppConfig, LayoutMode, NormRect, PanelId, RampId, Theme};
use focus_core::{
    ClockSnapshot, FocusCommand, FocusPhase, FocusStats, FocusStatus, FocusView, SkyReport,
    StopwatchView, TimerCommand, TimerStatus, TimerView, WorldRow,
};
use focus_renderer::{EffectColors, EffectParams, Pass, paint_callback};

use crate::actions::{RenderInfo, UiAction};
use crate::fmt;
use crate::layout::{self, Layout};
use crate::page::Page;
use crate::panels::clock::{self, ClockView};
use crate::panels::focus::{self as focus_panel, FocusPanelView};
use crate::panels::settings::{self, SettingsView};
use crate::panels::sky::{self as sky_panel, SkyView};
use crate::panels::stars::{StarsInputs, StarsPage};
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
    /// Sun/moon report (only filled while [`Dashboard::page`] is [`Page::Sky`] and a location is configured).
    pub sky: Option<&'a SkyReport>,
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

/// State of the Clock-page layout editor (M5): which panel is selected and an in-progress mouse drag.
#[derive(Debug, Clone, Copy)]
struct LayoutEdit {
    selected: PanelId,
    drag: Option<DragState>,
}

/// A mouse drag in progress. The pointer movement is accumulated *unsnapped* and applied to the rectangle the
/// panel had when the drag began, so slow drags (less than one grid step per frame) still move the panel.
#[derive(Debug, Clone, Copy)]
struct DragState {
    id: PanelId,
    start: NormRect,
    resize: bool,
    acc: egui::Vec2,
}

fn ramp_for(id: RampId) -> Ramp {
    match id {
        RampId::Standard => Ramp::standard(),
        RampId::Fine => Ramp::fine(),
        RampId::Blocks => Ramp::blocks(),
        RampId::Dots => Ramp::dots(),
    }
}

/// The dashboard state: configuration copy, theme, overlay flags and animation clock.
#[derive(Debug)]
pub struct Dashboard {
    config: AppConfig,
    theme: Theme,
    /// Every available theme (built-in + user), supplied by the shell; the UI itself does no file I/O.
    themes: Vec<Theme>,
    theme_notices: Vec<String>,
    /// The `config.theme` id the active [`Self::theme`] was resolved for (re-resolved when it changes).
    resolved_for: String,
    colors: UiColors,
    layout_edit: Option<LayoutEdit>,
    scene_ramp: RampId,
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
    /// The STARS page (M8); built the first time it is shown (loads the embedded catalogue).
    stars: Option<Box<StarsPage>>,
    /// Online small bodies waiting to be handed to the Stars page (optional online layer, ADR-0014).
    pending_online: Option<Vec<focus_cosmos::OnlineBody>>,
}

impl Dashboard {
    /// Creates the dashboard from a (validated) config and the resolved theme.
    #[must_use]
    pub fn new(config: AppConfig, theme: Theme, notice: Option<String>) -> Self {
        let colors = UiColors::from_theme(&theme);
        let resolved_for = config.theme.clone();
        let mut dash = Self {
            config,
            themes: vec![theme.clone()],
            theme,
            theme_notices: Vec::new(),
            resolved_for,
            colors,
            layout_edit: None,
            scene_ramp: RampId::Standard,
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
            stars: None,
            pending_online: None,
        };
        dash.sync_scene_ramp();
        dash
    }

    /// Supplies (or clears, with an empty list) the online small bodies for the Stars page.
    pub fn set_online_bodies(&mut self, bodies: Vec<focus_cosmos::OnlineBody>) {
        self.pending_online = Some(bodies);
    }

    /// Supplies the available themes (built-ins plus user themes) and any problems found while loading them.
    /// The active theme is re-resolved from `config.theme`; if that id is not (or no longer) available the display
    /// falls back to CHRONOS **without** changing the saved choice, so a theme file that comes back is used again.
    pub fn set_themes(&mut self, themes: Vec<Theme>, notices: Vec<String>) {
        if !themes.is_empty() {
            self.themes = themes;
        }
        self.theme_notices = notices;
        self.resolved_for.clear();
    }

    /// Re-resolves the active theme when the configured id changed or the theme list was replaced.
    fn sync_theme(&mut self) {
        if self.resolved_for == self.config.theme {
            return;
        }
        let found = self
            .themes
            .iter()
            .find(|t| t.id == self.config.theme)
            .cloned()
            .unwrap_or_else(|| {
                tracing::warn!(
                    "theme {:?} is not available; showing CHRONOS",
                    self.config.theme
                );
                Theme::chronos()
            });
        self.resolved_for.clone_from(&self.config.theme);
        if found != self.theme {
            self.colors = UiColors::from_theme(&found);
            self.theme = found;
            self.styled_unit = 0.0; // force the egui style to be rebuilt
        }
        self.sync_scene_ramp();
    }

    fn sync_scene_ramp(&mut self) {
        let ramp = self.config.ascii.ramp.resolve(self.theme.ascii.ramp);
        if ramp != self.scene_ramp {
            self.scene = OrbitScene::with_ramp(ramp_for(ramp));
            self.scene_ramp = ramp;
        }
    }

    /// Animation speed actually applied: the user's setting times the theme's multiplier. A user speed of 0
    /// (reduced motion) stays 0 whatever the theme says.
    fn anim_speed(&self) -> f64 {
        self.config.effects.animation_speed * self.theme.animation.speed
    }

    fn layout_options(&self, zen: bool) -> layout::Options {
        let p = &self.config.panels;
        layout::Options {
            telemetry: p.telemetry && !zen,
            ascii: p.ascii && !zen,
            hints: (p.hints || self.layout_edit.is_some()) && !zen,
            scale: self.theme.typography.scale as f32,
            density: self.theme.spacing.density as f32,
        }
    }

    /// Whether the Clock-page layout editor is active.
    #[must_use]
    pub fn editing_layout(&self) -> bool {
        self.layout_edit.is_some()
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
        let stars_busy = self.page == Page::Stars
            && self
                .stars
                .as_ref()
                .is_some_and(|s| s.is_active(self.last_input_time.unwrap_or(0.0)));
        stars_busy
            || e.animation_speed > 0.0
                && (e.background || self.config.panels.ascii || self.alerting)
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
        self.sync_theme();
        if self.page != Page::Clock || zen {
            self.layout_edit = None; // the editor only exists on the Clock page
        }
        // Distraction-free (zen): no side columns, no key hints (the status bar is simply not painted).
        let opts = self.layout_options(zen);
        // The saved layout applies to the Clock page only; the other pages always use the responsive layout so they
        // stay usable whatever the user arranged.
        let layout =
            if self.page == Page::Clock && !zen && self.config.layout.mode == LayoutMode::Custom {
                layout::compute_custom(screen, &opts, &self.config.layout)
            } else {
                layout::compute_with(screen, &opts)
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
        self.handle_keys(&ctx, fc, &layout, &mut actions);

        self.paint_background(ui, screen, fc);

        // Whole-screen click target, registered first so every widget above it takes priority.
        if ui
            .interact(screen, Id::unique("focus_background_click"), Sense::click())
            .double_clicked()
        {
            actions.push(UiAction::ToggleFullscreen);
        }

        self.paint_panels(ui, &layout, fc, &mut actions);
        self.paint_layout_editor(ui, &layout);
        self.paint_alert_and_flash(ui, &layout, fc, &mut actions);

        if self.settings_open {
            let view = SettingsView {
                colors: &self.colors,
                unit: layout.unit,
                fullscreen: fc.fullscreen,
                notice: self.notice.as_deref(),
                theme_notices: &self.theme_notices,
                themes: &self.themes,
                layout_custom: self.config.layout.mode == LayoutMode::Custom,
                max_height: screen.height() * 0.9,
            };
            let outcome = settings::show(&ctx, &mut self.config, &view);
            if outcome.close {
                self.settings_open = false;
            }
            if let Some(fs) = outcome.set_fullscreen {
                actions.push(UiAction::SetFullscreen(fs));
            }
            if outcome.edit_layout && self.page == Page::Clock && !zen {
                self.settings_open = false;
                self.layout_edit = Some(LayoutEdit {
                    selected: PanelId::Clock,
                    drag: None,
                });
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
        self.anim_time = (self.anim_time + dt * self.anim_speed()) % ANIM_TIME_WRAP_S;
    }

    /// Whether keystrokes belong to a text field (or a settings widget) rather than to the dashboard shortcuts.
    fn typing(&self, ctx: &Context) -> bool {
        ctx.text_edit_focused() || (self.settings_open && ctx.egui_wants_keyboard_input())
    }

    fn handle_keys(
        &mut self,
        ctx: &Context,
        fc: &FrameContext<'_>,
        l: &Layout,
        actions: &mut Vec<UiAction>,
    ) {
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
            } else if self.layout_edit.is_some() {
                self.layout_edit = None;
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
        if self.layout_edit.is_some() {
            self.handle_layout_keys(ctx, l);
        }
        // Shift+Tab first: egui's matching ignores an extra Shift, so plain Tab would swallow it.
        if press(Modifiers::SHIFT, Key::Tab) {
            self.page = self.page.prev();
            self.zen = false;
        }
        if press(Modifiers::NONE, Key::Tab) {
            self.page = self.page.next();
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
            Page::Stars => {
                let now = fc.clock.utc.as_millisecond() as f64 / 1000.0;
                let page = self
                    .stars
                    .get_or_insert_with(|| Box::new(StarsPage::new(now)));
                if let Some(b) = self.pending_online.take() {
                    page.set_online_bodies(&b);
                }
                let acts = page.handle_keys(ctx, &mut self.config.stars, now);
                actions.extend(acts);
            }
            Page::Clock | Page::World | Page::Sky => {}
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
        if press(Modifiers::NONE, Key::C) && !self.themes.is_empty() {
            let i = self
                .themes
                .iter()
                .position(|t| t.id == self.config.theme)
                .map_or(0, |i| i + 1);
            let next = &self.themes[i % self.themes.len()];
            self.config.theme.clone_from(&next.id);
            self.pending_flash = Some(format!("THEME: {}", next.name));
        }
        if press(Modifiers::NONE, Key::L) && self.page == Page::Clock && !self.zen() {
            self.layout_edit = match self.layout_edit {
                Some(_) => None,
                None => Some(LayoutEdit {
                    selected: PanelId::Clock,
                    drag: None,
                }),
            };
        }
    }

    // ---- layout editor (M5) ------------------------------------------------------------------

    /// The rectangle `id` currently occupies on screen, if it is shown.
    fn panel_rect(l: &Layout, id: PanelId) -> Option<Rect> {
        match id {
            PanelId::Clock => Some(l.center),
            PanelId::Telemetry => l.left,
            PanelId::Ascii => l.right,
        }
    }

    /// Switches from the automatic layout to the saved one **without a visual jump**: every saved rectangle is set
    /// to where its panel is right now. Called lazily, on the first actual edit, so merely opening the editor never
    /// changes the configuration.
    fn freeze_layout(&mut self, l: &Layout) {
        if self.config.layout.mode == LayoutMode::Custom {
            return;
        }
        for id in PanelId::ALL {
            if let Some(r) = Self::panel_rect(l, id) {
                self.config
                    .layout
                    .set_rect(id, layout::normalize(l.band, r));
            }
        }
        self.config.layout.mode = LayoutMode::Custom;
    }

    /// Keyboard side of the editor: 1/2/3 select, arrows move, Shift+arrows resize, R resets.
    fn handle_layout_keys(&mut self, ctx: &Context, l: &Layout) {
        let press = |mods: Modifiers, key: Key| ctx.input_mut(|i| i.consume_key(mods, key));
        let Some(mut edit) = self.layout_edit else {
            return;
        };
        for (key, id) in [
            (Key::Num1, PanelId::Clock),
            (Key::Num2, PanelId::Telemetry),
            (Key::Num3, PanelId::Ascii),
        ] {
            if press(Modifiers::NONE, key) && Self::panel_rect(l, id).is_some() {
                edit.selected = id;
            }
        }
        self.layout_edit = Some(edit);
        if press(Modifiers::NONE, Key::R) {
            self.config.layout.reset();
            self.pending_flash = Some("LAYOUT RESET".to_owned());
            return;
        }
        let id = edit.selected;
        if Self::panel_rect(l, id).is_none() {
            return;
        }
        let step = focus_config::GRID;
        for (key, dx, dy) in [
            (Key::ArrowLeft, -step, 0.0),
            (Key::ArrowRight, step, 0.0),
            (Key::ArrowUp, 0.0, -step),
            (Key::ArrowDown, 0.0, step),
        ] {
            // egui ignores an extra Shift when matching, so the more specific shortcut must be checked first.
            let resized = press(Modifiers::SHIFT, key);
            let moved = !resized && press(Modifiers::NONE, key);
            if moved || resized {
                self.freeze_layout(l);
                let r = self.config.layout.rect(id);
                let r = if resized {
                    r.resized_by(dx, dy)
                } else {
                    r.moved_by(dx, dy)
                };
                self.config.layout.set_rect(id, r);
            }
        }
    }

    /// Mouse side of the editor plus the overlay: outlines, labels and resize handles over the Clock page.
    fn paint_layout_editor(&mut self, ui: &mut Ui, l: &Layout) {
        let Some(mut edit) = self.layout_edit else {
            return;
        };
        let (c, u) = (self.colors, l.unit);
        let (bw, bh) = (
            f64::from(l.band.width()).max(1.0),
            f64::from(l.band.height()).max(1.0),
        );
        for id in PanelId::ALL {
            let Some(rect) = Self::panel_rect(l, id) else {
                continue;
            };
            let selected = edit.selected == id;
            let move_resp = ui.interact(
                rect,
                Id::unique(("focus_layout_move", id.label())),
                Sense::click_and_drag(),
            );
            let handle = Rect::from_min_size(
                egui::pos2(rect.max.x - 22.0 * u, rect.max.y - 22.0 * u),
                egui::vec2(22.0 * u, 22.0 * u),
            );
            let size_resp = ui.interact(
                handle,
                Id::unique(("focus_layout_resize", id.label())),
                Sense::drag(),
            );

            for (resp, resize) in [(&size_resp, true), (&move_resp, false)] {
                if resp.drag_started() {
                    edit.selected = id;
                    self.freeze_layout(l);
                    edit.drag = Some(DragState {
                        id,
                        start: self.config.layout.rect(id),
                        resize,
                        acc: egui::Vec2::ZERO,
                    });
                } else if resp.clicked() {
                    edit.selected = id;
                }
                if let Some(d) = edit.drag.as_mut()
                    && resp.dragged()
                    && d.id == id
                    && d.resize == resize
                {
                    d.acc += resp.drag_delta();
                    let (dx, dy) = (f64::from(d.acc.x) / bw, f64::from(d.acc.y) / bh);
                    let r = if d.resize {
                        d.start.resized_by(dx, dy)
                    } else {
                        d.start.moved_by(dx, dy)
                    };
                    self.config.layout.set_rect(id, r);
                }
                if resp.drag_stopped() {
                    edit.drag = None;
                }
            }

            // Overlay.
            let painter = ui.painter();
            let (stroke_c, fill) = if selected {
                (c.accent, UiColors::fade(c.accent, 0.10))
            } else {
                (c.secondary, UiColors::fade(c.secondary, 0.05))
            };
            painter.rect_filled(rect, 0.0, fill);
            painter.rect_stroke(
                rect,
                0.0,
                egui::Stroke::new(if selected { 2.0 } else { 1.0 }, stroke_c),
                egui::StrokeKind::Inside,
            );
            let n = self.config.layout.rect(id);
            // Bottom-left: the top-left is where the panel draws its own title.
            painter.text(
                egui::pos2(rect.min.x + 8.0 * u, rect.max.y - 6.0 * u),
                egui::Align2::LEFT_BOTTOM,
                format!(
                    "{}  {:.0}%×{:.0}%",
                    id.label(),
                    n.w.min(1.0) * 100.0,
                    n.h.min(1.0) * 100.0
                ),
                bold(12.0 * u),
                stroke_c,
            );
            painter.rect_filled(handle.shrink(4.0 * u), 0.0, stroke_c);
        }
        self.layout_edit = Some(edit);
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
            if self.layout_edit.is_some() {
                status::draw_edit_hints(ui.painter(), h, &c, u);
            } else {
                status::draw_hints(ui.painter(), h, self.page, &c, u);
            }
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
            Page::Sky => sky_panel::draw(
                ui,
                l.center,
                &SkyView {
                    report: fc.sky,
                    location_enabled: self.config.location.enabled,
                    colors: &c,
                    unit: u,
                },
            ),
            Page::Stars => {
                let now = fc.clock.utc.as_millisecond() as f64 / 1000.0;
                let loc = &self.config.location;
                let observer = (loc.enabled).then_some((loc.latitude, loc.longitude));
                let hints = self.config.panels.hints;
                let page = self
                    .stars
                    .get_or_insert_with(|| Box::new(StarsPage::new(now)));
                let acts = page.draw(
                    ui,
                    l.center,
                    &StarsInputs {
                        unix_s: now,
                        observer,
                        config: &self.config.stars,
                        hints,
                        colors: &c,
                        unit: u,
                    },
                );
                actions.extend(acts);
            }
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

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use focus_config::{LayoutMode, NormRect, Theme};
    use focus_core::{
        ClockEngine, ClockZone, FocusEngine, FocusSettings, FocusStats, ManualTimeSource,
        Stopwatch, TimeSource, Timestamp,
    };

    use super::*;

    /// Runs `frames` frames of the dashboard in a headless egui context and returns every action it produced.
    fn run(
        dash: &mut Dashboard,
        w: f32,
        h: f32,
        frames: usize,
        events: Vec<egui::Event>,
    ) -> Vec<UiAction> {
        let mut per_frame = vec![Vec::new(); frames.max(1)];
        per_frame[0] = events;
        run_frames(dash, w, h, per_frame)
    }

    /// Like [`run`] but with explicit events for every frame (one context for the whole sequence).
    fn run_frames(
        dash: &mut Dashboard,
        w: f32,
        h: f32,
        per_frame: Vec<Vec<egui::Event>>,
    ) -> Vec<UiAction> {
        run_frames_sky(dash, w, h, per_frame, None)
    }

    fn run_frames_sky(
        dash: &mut Dashboard,
        w: f32,
        h: f32,
        per_frame: Vec<Vec<egui::Event>>,
        sky: Option<&SkyReport>,
    ) -> Vec<UiAction> {
        let source = Arc::new(ManualTimeSource::new(
            Timestamp::from_second(1_700_000_000).unwrap(),
        ));
        let engine = ClockEngine::new(source.clone(), ClockZone::System);
        let snapshot = engine.snapshot();
        let focus_engine = FocusEngine::new();
        let focus_view = focus_engine.view(snapshot.utc, &FocusSettings::default());
        let stopwatch = Stopwatch::new().view(source.monotonic());
        let stats = FocusStats::default();
        let render = RenderInfo::default();
        let ctx = Context::default();
        let mut all = Vec::new();
        for (i, events) in per_frame.into_iter().enumerate() {
            let input = egui::RawInput {
                screen_rect: Some(Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(w, h))),
                time: Some(i as f64 / 60.0),
                events,
                ..Default::default()
            };
            let mut out = ctx.run_ui(input, |ui| {
                let fc = FrameContext {
                    clock: &snapshot,
                    render: &render,
                    fullscreen: false,
                    timers: &[],
                    stopwatch: &stopwatch,
                    world: &[],
                    sky,
                    focus: &focus_view,
                    focus_stats: &stats,
                };
                all.extend(dash.show(ui, &fc));
            });
            out.textures_delta.clear(); // headless: nothing uploads textures
        }
        all
    }

    fn key(k: Key, shift: bool) -> Vec<egui::Event> {
        vec![egui::Event::Key {
            key: k,
            physical_key: Some(k),
            pressed: true,
            repeat: false,
            modifiers: if shift {
                Modifiers::SHIFT
            } else {
                Modifiers::NONE
            },
        }]
    }

    fn dash() -> Dashboard {
        Dashboard::new(AppConfig::default(), Theme::chronos(), None)
    }

    #[test]
    fn every_builtin_theme_renders_at_many_sizes_without_panicking() {
        for theme in Theme::builtins() {
            let cfg = AppConfig {
                theme: theme.id.clone(),
                ..AppConfig::default()
            };
            let mut d = Dashboard::new(cfg, theme, None);
            d.set_themes(Theme::builtins(), Vec::new());
            for (w, h) in [
                (640.0, 400.0),
                (1280.0, 720.0),
                (1920.0, 1080.0),
                (3840.0, 2160.0),
            ] {
                run(&mut d, w, h, 2, Vec::new());
            }
        }
    }

    #[test]
    fn custom_layouts_with_extreme_rectangles_render() {
        let mut d = dash();
        d.config_mut().layout.mode = LayoutMode::Custom;
        for r in [
            NormRect::new(0.0, 0.0, 0.1, 0.15), // the minimum
            NormRect::new(0.9, 0.85, 0.1, 0.15),
            NormRect::new(0.0, 0.0, 1.0, 1.0),
        ] {
            for id in PanelId::ALL {
                d.config_mut().layout.set_rect(id, r);
            }
            for (w, h) in [(640.0, 400.0), (1920.0, 1080.0)] {
                run(&mut d, w, h, 2, Vec::new());
            }
        }
    }

    #[test]
    fn theme_key_cycles_through_the_available_themes_and_wraps() {
        let mut d = dash();
        d.set_themes(Theme::builtins(), Vec::new());
        let ids: Vec<String> = Theme::builtins().into_iter().map(|t| t.id).collect();
        let mut seen = vec![d.config().theme.clone()];
        for _ in 0..ids.len() {
            let actions = run(&mut d, 1280.0, 720.0, 1, key(Key::C, false));
            assert!(actions.contains(&UiAction::ConfigChanged));
            seen.push(d.config().theme.clone());
        }
        assert_eq!(seen.first(), seen.last(), "wraps around: {seen:?}");
        assert_eq!(
            seen.iter().collect::<std::collections::HashSet<_>>().len(),
            ids.len()
        );
    }

    #[test]
    fn unknown_theme_falls_back_for_display_but_keeps_the_saved_choice() {
        let cfg = AppConfig {
            theme: "gone".to_owned(),
            ..AppConfig::default()
        };
        let mut d = Dashboard::new(cfg, Theme::chronos(), None);
        d.set_themes(Theme::builtins(), Vec::new());
        run(&mut d, 1280.0, 720.0, 2, Vec::new());
        assert_eq!(d.theme.id, "chronos");
        assert_eq!(d.config().theme, "gone");
    }

    #[test]
    fn opening_the_editor_changes_nothing_until_the_first_edit() {
        let mut d = dash();
        let before = d.config().clone();
        let actions = run(&mut d, 1280.0, 720.0, 2, key(Key::L, false));
        assert!(d.editing_layout());
        assert_eq!(
            *d.config(),
            before,
            "entering edit mode must not modify the config"
        );
        assert!(!actions.contains(&UiAction::ConfigChanged));
    }

    #[test]
    fn first_keyboard_edit_freezes_the_auto_layout_then_moves_the_panel() {
        let mut d = dash();
        run(&mut d, 1280.0, 720.0, 1, key(Key::L, false));
        let actions = run(&mut d, 1280.0, 720.0, 1, key(Key::ArrowRight, false));
        assert!(actions.contains(&UiAction::ConfigChanged));
        assert_eq!(d.config().layout.mode, LayoutMode::Custom);
        for id in PanelId::ALL {
            assert!(d.config().layout.rect(id).is_valid());
        }
        // The clock moved one grid step to the right of where the automatic layout had put it.
        let frozen = d.config().layout.clock;
        assert!(frozen.x > 0.1, "{frozen:?}");
    }

    #[test]
    fn selection_keys_resize_and_reset_work() {
        let mut d = dash();
        run(&mut d, 1280.0, 720.0, 1, key(Key::L, false));
        run(&mut d, 1280.0, 720.0, 1, key(Key::Num2, false)); // telemetry
        let w0 = {
            run(&mut d, 1280.0, 720.0, 1, key(Key::ArrowRight, true));
            d.config().layout.telemetry.w
        };
        run(&mut d, 1280.0, 720.0, 1, key(Key::ArrowRight, true));
        assert!(d.config().layout.telemetry.w > w0);
        run(&mut d, 1280.0, 720.0, 1, key(Key::R, false));
        assert_eq!(d.config().layout, focus_config::LayoutConfig::default());
    }

    #[test]
    fn escape_leaves_the_editor_and_tab_ends_it() {
        let mut d = dash();
        run(&mut d, 1280.0, 720.0, 1, key(Key::L, false));
        assert!(d.editing_layout());
        run(&mut d, 1280.0, 720.0, 1, key(Key::Escape, false));
        assert!(!d.editing_layout());
        run(&mut d, 1280.0, 720.0, 1, key(Key::L, false));
        run(&mut d, 1280.0, 720.0, 1, key(Key::Tab, false)); // to the Timers page
        run(&mut d, 1280.0, 720.0, 1, Vec::new());
        assert!(!d.editing_layout());
    }

    fn pointer(pos: egui::Pos2) -> egui::Event {
        egui::Event::PointerMoved(pos)
    }

    fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
        egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        }
    }

    /// Enters the editor, then drags from `from` to `to` in small steps.
    fn drag(d: &mut Dashboard, from: egui::Pos2, to: egui::Pos2) {
        let mut frames = vec![
            key(Key::L, false),
            vec![pointer(from)],
            vec![button(from, true)],
        ];
        for step in 1..=10 {
            let t = step as f32 / 10.0;
            frames.push(vec![pointer(from + (to - from) * t)]);
        }
        frames.push(vec![button(to, false)]);
        frames.push(Vec::new());
        run_frames(d, 1280.0, 720.0, frames);
    }

    fn auto_layout() -> Layout {
        let screen = Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 720.0));
        layout::compute_with(screen, &layout::Options::new(true, true, true))
    }

    #[test]
    fn dragging_a_panel_moves_it_and_saves_a_custom_layout() {
        let mut d = dash();
        let l = auto_layout();
        let from = l.center.center();
        drag(&mut d, from, from + egui::vec2(60.0, 40.0));
        let cfg = &d.config().layout;
        assert_eq!(cfg.mode, LayoutMode::Custom);
        let frozen = layout::normalize(l.band, l.center);
        assert!(
            cfg.clock.x > frozen.x + 0.02,
            "{:?} vs {frozen:?}",
            cfg.clock
        );
        assert!(cfg.clock.is_valid());
        assert!(
            (cfg.clock.w - frozen.w).abs() < 0.03,
            "size unchanged by a move"
        );
    }

    #[test]
    fn dragging_the_corner_handle_resizes() {
        let mut d = dash();
        let l = auto_layout();
        let u = l.unit;
        let corner = egui::pos2(l.center.max.x - 8.0 * u, l.center.max.y - 8.0 * u);
        drag(&mut d, corner, corner - egui::vec2(120.0, 90.0));
        let cfg = &d.config().layout;
        let frozen = layout::normalize(l.band, l.center);
        assert_eq!(cfg.mode, LayoutMode::Custom);
        assert!(
            cfg.clock.w < frozen.w - 0.03,
            "{:?} vs {frozen:?}",
            cfg.clock
        );
        assert!(cfg.clock.h < frozen.h - 0.03);
        assert!(
            (cfg.clock.x - frozen.x).abs() < 0.03,
            "top-left corner stays"
        );
    }

    #[test]
    fn a_wild_drag_stays_inside_the_band() {
        let mut d = dash();
        let l = auto_layout();
        let from = l.center.center();
        drag(&mut d, from, egui::pos2(-5000.0, 9000.0));
        assert!(d.config().layout.clock.is_valid());
        assert!(d.config().layout.clock.x >= 0.0);
    }

    #[test]
    fn shift_tab_goes_back_and_tab_goes_forward() {
        let mut d = dash();
        run(&mut d, 1280.0, 720.0, 1, key(Key::Tab, false));
        assert_eq!(d.page(), Page::Timers);
        run(&mut d, 1280.0, 720.0, 1, key(Key::Tab, true));
        assert_eq!(d.page(), Page::Clock);
        run(&mut d, 1280.0, 720.0, 1, key(Key::Tab, true));
        assert_eq!(d.page(), Page::Stars, "wraps backwards");
    }

    fn to_stars(d: &mut Dashboard, w: f32, h: f32) {
        for _ in 0..6 {
            run(d, w, h, 1, key(Key::Tab, false));
        }
        assert_eq!(d.page(), Page::Stars);
    }

    #[test]
    fn the_stars_page_renders_every_scale_at_many_sizes_with_and_without_a_location() {
        for enabled in [false, true] {
            for (w, h) in [
                (320.0, 240.0),
                (640.0, 400.0),
                (1280.0, 720.0),
                (3840.0, 2160.0),
            ] {
                let mut cfg = AppConfig::default();
                cfg.location.enabled = enabled;
                cfg.location.latitude = 51.5;
                cfg.location.longitude = -0.1;
                let mut d = Dashboard::new(cfg, Theme::chronos(), None);
                to_stars(&mut d, w, h);
                for k in [
                    Key::Num1,
                    Key::Num2,
                    Key::Num3,
                    Key::Num4,
                    Key::Num5,
                    Key::Num6,
                ] {
                    run(&mut d, w, h, 2, key(k, false));
                }
            }
        }
    }

    #[test]
    fn stars_overlay_keys_toggle_the_config_and_ask_for_it_to_be_saved() {
        let mut d = dash();
        to_stars(&mut d, 1280.0, 720.0);
        assert!(d.config().stars.constellations);
        let actions = run(&mut d, 1280.0, 720.0, 1, key(Key::B, false));
        assert!(!d.config().stars.constellations);
        assert!(actions.contains(&UiAction::ConfigChanged));
        run(&mut d, 1280.0, 720.0, 1, key(Key::G, false));
        assert!(d.config().stars.grid);
        run(&mut d, 1280.0, 720.0, 1, key(Key::V, false));
        run(&mut d, 1280.0, 720.0, 1, key(Key::O, false));
        run(&mut d, 1280.0, 720.0, 1, key(Key::D, false));
        let c = &d.config().stars;
        assert!(!c.labels && !c.orbits && !c.deep_sky);
        assert!(!c.online.enabled, "no key can switch the network on");
    }

    #[test]
    fn stars_page_survives_time_travel_search_and_a_mouse_session() {
        let mut d = dash();
        to_stars(&mut d, 1280.0, 720.0);
        for k in [
            Key::CloseBracket,
            Key::CloseBracket,
            Key::CloseBracket,
            Key::Space,
            Key::OpenBracket,
            Key::Comma,
            Key::Period,
            Key::Num0,
            Key::R,
        ] {
            run(&mut d, 1280.0, 720.0, 1, key(k, false));
        }
        // Search: open, type, move, choose.
        run(&mut d, 1280.0, 720.0, 2, key(Key::Slash, false));
        run(
            &mut d,
            1280.0,
            720.0,
            2,
            vec![egui::Event::Text("mars".to_owned())],
        );
        run(&mut d, 1280.0, 720.0, 1, key(Key::ArrowDown, false));
        run(&mut d, 1280.0, 720.0, 2, key(Key::Enter, false));
        // Mouse: drag and wheel, then click in the middle of the view.
        let c = egui::pos2(640.0, 360.0);
        run(&mut d, 1280.0, 720.0, 1, vec![egui::Event::PointerMoved(c)]);
        run(&mut d, 1280.0, 720.0, 1, vec![egui::Event::Zoom(1.3)]);
        for scale_key in [
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num1,
        ] {
            run(&mut d, 1280.0, 720.0, 1, key(scale_key, false));
            run(
                &mut d,
                1280.0,
                720.0,
                1,
                vec![
                    egui::Event::PointerButton {
                        pos: c,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: c,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: Modifiers::NONE,
                    },
                ],
            );
        }
        assert_eq!(d.page(), Page::Stars);
    }

    #[test]
    fn the_sky_page_renders_with_and_without_a_location_at_many_sizes() {
        use focus_core::Observer;
        let snapshot = ClockEngine::new(
            Arc::new(ManualTimeSource::new(
                Timestamp::from_second(1_718_974_800).unwrap(),
            )),
            ClockZone::iana("Europe/London").unwrap(),
        )
        .snapshot();
        let fmt = focus_core::TimeFormat {
            hour12: true,
            seconds: false,
            millis: false,
        };
        let observers = [
            Observer::new("LONDON", 51.5074, -0.1278).unwrap(),
            Observer::new("", 69.65, 18.96).unwrap(), // midnight sun: no sunrise/sunset
            Observer::new("SOUTH POLE", -90.0, 0.0).unwrap(),
        ];
        for (w, h) in [
            (320.0, 240.0),
            (640.0, 400.0),
            (1280.0, 720.0),
            (3840.0, 2160.0),
        ] {
            // No location configured, location enabled but unavailable, and real reports.
            for enabled in [false, true] {
                let mut cfg = AppConfig::default();
                cfg.location.enabled = enabled;
                let mut d = Dashboard::new(cfg, Theme::chronos(), None);
                // Tab five times from Clock to reach SKY.
                for _ in 0..5 {
                    run(&mut d, w, h, 1, key(Key::Tab, false));
                }
                assert_eq!(d.page(), Page::Sky);
                run(&mut d, w, h, 2, Vec::new());
            }
            for o in &observers {
                let report = SkyReport::compute(&snapshot, o, fmt).unwrap();
                let mut d = dash();
                for _ in 0..5 {
                    run(&mut d, w, h, 1, key(Key::Tab, false));
                }
                run_frames_sky(&mut d, w, h, vec![Vec::new(), Vec::new()], Some(&report));
            }
        }
    }

    #[test]
    fn the_editor_is_unavailable_off_the_clock_page() {
        let mut d = dash();
        run(&mut d, 1280.0, 720.0, 1, key(Key::Tab, false));
        run(&mut d, 1280.0, 720.0, 1, key(Key::L, false));
        assert!(!d.editing_layout());
    }

    #[test]
    fn user_animation_speed_zero_stays_zero_whatever_the_theme_says() {
        let mut theme = Theme::chronos();
        theme.animation.speed = 2.0;
        let cfg = AppConfig {
            effects: focus_config::EffectsConfig {
                animation_speed: 0.0,
                ..focus_config::EffectsConfig::default()
            },
            ..AppConfig::default()
        };
        let mut d = Dashboard::new(cfg, theme, None);
        assert_eq!(d.anim_speed(), 0.0);
        run(&mut d, 1280.0, 720.0, 3, Vec::new());
        assert_eq!(d.anim_time, 0.0);
        assert!(!d.is_animating());
    }

    #[test]
    fn ramp_follows_theme_unless_the_user_overrides() {
        let mut theme = Theme::chronos();
        theme.ascii.ramp = RampId::Blocks;
        let mut d = Dashboard::new(AppConfig::default(), theme, None);
        assert_eq!(d.scene_ramp, RampId::Blocks);
        d.config_mut().ascii.ramp = focus_config::RampChoice::Dots;
        d.sync_scene_ramp();
        assert_eq!(d.scene_ramp, RampId::Dots);
    }
}
