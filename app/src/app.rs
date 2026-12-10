//! The application shell: the only place that knows about eframe, window commands and persistence.
//!
//! Each frame it (1) reads the clock, (2) lets the UI draw and collect [`UiAction`]s, (3) executes those actions,
//! (4) persists changed configuration (debounced), and (5) schedules the next repaint from the performance policy.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::CreationContext;
use egui::{Context, ViewportCommand};
use focus_config::{AppConfig, AppState, ConfigStore, HourFormat, Theme, ThemeCatalog, TomlStore};
use focus_core::{
    ClockEngine, ClockWatch, ClockZone, FocusEngine, FocusSettings, FocusStats, JumpKind, Outcome,
    Stopwatch, SystemTimeSource, Tick, TimeFormat, TimerSet, WorldClock, WorldSpec,
};
use focus_ui::{Dashboard, FrameContext, Page, RenderInfo, UiAction};

use crate::persist;
use crate::repaint::{self, Ema, Governor, INTERACTIVE_WINDOW_S, PolicyInputs, RepaintPlan};

/// Wait this long after the last change before writing the config (collapses slider drags into one write).
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// How often the themes folder is checked for edits (hot reload). A poll of at most 32 `stat` calls.
const THEME_POLL: Duration = Duration::from_secs(2);
/// Everything `main` resolved before the window exists.
#[derive(Debug)]
pub struct Startup {
    /// Validated configuration.
    pub config: AppConfig,
    /// Notice to show in the settings overlay (config recovery), if any.
    pub notice: Option<String>,
    /// Where to persist changes; `None` if no safe directory exists (settings then live in memory only).
    pub store: Option<ConfigStore>,
    /// Validated runtime state (timers, stopwatch) from `state.toml`.
    pub state: AppState,
    /// Where to persist the state; `None` when there is no safe directory.
    pub state_store: Option<TomlStore<AppState>>,
    /// Built-in and user themes (user themes come from `themes/` next to `config.toml`).
    pub themes: ThemeCatalog,
}

/// The eframe application.
pub struct FocusClockApp {
    engine: ClockEngine,
    dashboard: Dashboard,
    store: Option<ConfigStore>,
    save_due: Option<Instant>,
    save_error_logged: bool,
    themes: ThemeCatalog,
    next_theme_poll: Instant,

    timers: TimerSet,
    stopwatch: Stopwatch,
    focus: FocusEngine,
    watch: ClockWatch,
    world: WorldClock,
    state_store: Option<TomlStore<AppState>>,
    state_due: Option<Instant>,
    state_error_logged: bool,

    frame_interval: Ema,
    governor: Governor,
    last_plan: Option<RepaintPlan>,
    adapter: String,
    backend: String,

    last_interaction_s: f64,
    last_pointer_move_s: f64,
    cursor_hidden: bool,
}

impl std::fmt::Debug for FocusClockApp {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("FocusClockApp")
            .field("adapter", &self.adapter)
            .field("backend", &self.backend)
            .finish_non_exhaustive()
    }
}

impl FocusClockApp {
    /// Builds the app inside eframe's creation callback (the wgpu device exists by now).
    pub fn new(cc: &CreationContext<'_>, startup: Startup) -> Self {
        let theme = startup
            .themes
            .get(&startup.config.theme)
            .cloned()
            .unwrap_or_else(|| Theme::resolve(&startup.config.theme));
        focus_ui::install(&cc.egui_ctx, &theme);

        let (adapter, backend) = match cc.wgpu_render_state.as_ref() {
            Some(rs) => {
                focus_renderer::register(rs);
                let info = rs.adapter.get_info();
                tracing::info!(adapter = %info.name, backend = ?info.backend, device_type = ?info.device_type, "GPU adapter");
                (info.name, format!("{:?}", info.backend))
            }
            None => {
                tracing::error!("no wgpu render state: GPU effects are unavailable");
                ("none".to_owned(), "none".to_owned())
            }
        };

        let engine = ClockEngine::new(Arc::new(SystemTimeSource::new()), ClockZone::System);

        // Restart recovery (ADR-0006): rebuild timers/stopwatch from state.toml. Timers that elapsed while the app
        // was closed come back as Elapsed (marked "missed"); the alert banner shows them until dismissed.
        let (now, mono) = (engine.source().now_utc(), engine.source().monotonic());
        let focus_cfg = persist::focus_settings(&startup.config.focus);
        let restored = persist::restore(&startup.state, mono, now, &focus_cfg);
        let (timers, stopwatch, focus) = (restored.timers, restored.stopwatch, restored.focus);
        let missed = restored.timer_events;
        if !missed.is_empty() {
            tracing::info!(
                count = missed.len(),
                "timers elapsed while the app was closed"
            );
        }
        let focus_missed = !restored.focus_events.is_empty();
        if focus_missed {
            tracing::info!("a focus phase ended while the app was closed (recorded as missed)");
        }

        let specs: Vec<WorldSpec> = startup
            .config
            .world
            .zones
            .iter()
            .map(|z| WorldSpec {
                label: z.label.clone(),
                zone: z.zone.clone(),
            })
            .collect();
        let (world, unknown) = WorldClock::new(&specs);
        let mut notice = startup.notice;
        if !unknown.is_empty() {
            tracing::warn!(?unknown, "unknown world-clock zones ignored");
            let msg = format!("Unknown time zone(s) ignored: {}.", unknown.join(", "));
            notice = Some(notice.map_or(msg.clone(), |n| format!("{n} {msg}")));
        }

        let mut dashboard = Dashboard::new(startup.config, theme, notice);
        dashboard.set_themes(startup.themes.to_vec(), startup.themes.notices().to_vec());
        let mut app = Self {
            engine,
            dashboard,
            store: startup.store,
            save_due: None,
            save_error_logged: false,
            themes: startup.themes,
            next_theme_poll: Instant::now() + THEME_POLL,
            timers,
            stopwatch,
            focus,
            watch: ClockWatch::new(),
            world,
            state_store: startup.state_store,
            state_due: None,
            state_error_logged: false,
            frame_interval: Ema::default(),
            governor: Governor::default(),
            last_plan: None,
            adapter,
            backend,
            last_interaction_s: f64::NEG_INFINITY,
            last_pointer_move_s: 0.0,
            cursor_hidden: false,
        };
        if !missed.is_empty() || focus_missed {
            app.mark_state_dirty(); // the Elapsed (missed) state must not fire again after another restart
        }
        if focus_missed {
            app.dashboard
                .flash("A FOCUS PHASE ENDED WHILE AWAY (RECORDED AS MISSED, NOT COUNTED)");
        }
        app
    }

    fn focus_settings(&self) -> FocusSettings {
        persist::focus_settings(&self.dashboard.config().focus)
    }

    fn render_info(&self, plan: Option<&RepaintPlan>) -> RenderInfo {
        let dt = self.frame_interval.get().unwrap_or(0.0);
        RenderInfo {
            fps: if dt > 0.0 { (1.0 / dt) as f32 } else { 0.0 },
            frame_ms: (dt * 1000.0) as f32,
            target_fps: plan.map_or(0.0, |p| p.target_fps as f32),
            adapter: self.adapter.clone(),
            backend: self.backend.clone(),
            full_quality: plan.is_none_or(|p| p.full_quality),
        }
    }

    fn track_input(&mut self, ctx: &Context, now_s: f64) {
        let (active, moved) = ctx.input(|i| {
            (
                !i.events.is_empty() || i.pointer.any_down(),
                i.pointer.delta() != egui::Vec2::ZERO,
            )
        });
        if active || moved {
            self.last_interaction_s = now_s;
        }
        if moved || active {
            self.last_pointer_move_s = now_s;
        }
    }

    fn track_frame_time(&mut self, ctx: &Context) {
        let dt = f64::from(ctx.input(|i| i.unstable_dt));
        // Gaps longer than half a second are idle waits (static display), not slow frames.
        if dt > 0.0 && dt < 0.5 {
            self.frame_interval.update(dt, dt);
        }
    }

    fn apply(&mut self, action: UiAction, ctx: &Context, fullscreen: bool) {
        let (now, mono) = (
            self.engine.source().now_utc(),
            self.engine.source().monotonic(),
        );
        match action {
            UiAction::Timer(cmd) => {
                // Bring the machines up to date first so the command acts on the current state.
                self.timers.tick(now);
                match self.timers.apply(cmd, now) {
                    Ok(_) => self.mark_state_dirty(),
                    Err(e) => self.dashboard.flash(e.to_string().to_uppercase()),
                }
            }
            UiAction::Focus(cmd) => {
                let cfg = self.focus_settings();
                self.focus.tick(now, &cfg); // act on up-to-date state, as for timers
                if self.focus.apply(cmd, now, &cfg) {
                    self.mark_state_dirty();
                }
            }
            UiAction::Stopwatch(cmd) => {
                self.stopwatch.apply(cmd, mono, now);
                self.mark_state_dirty();
            }
            UiAction::ToggleFullscreen => self.set_fullscreen(ctx, !fullscreen),
            UiAction::SetFullscreen(on) => self.set_fullscreen(ctx, on),
            UiAction::ConfigChanged => self.mark_dirty(),
            UiAction::Quit => ctx.send_viewport_cmd(ViewportCommand::Close),
        }
    }

    fn set_fullscreen(&mut self, ctx: &Context, on: bool) {
        ctx.send_viewport_cmd(ViewportCommand::Fullscreen(on));
        self.dashboard.config_mut().display.fullscreen = on;
        self.mark_dirty();
    }

    fn mark_state_dirty(&mut self) {
        self.state_due = Some(Instant::now() + SAVE_DEBOUNCE);
        self.state_error_logged = false;
    }

    fn flush_state(&mut self, force: bool) {
        let Some(due) = self.state_due else { return };
        if !force && Instant::now() < due {
            return;
        }
        self.state_due = None;
        let Some(store) = &self.state_store else {
            return;
        };
        let (now, mono) = (
            self.engine.source().now_utc(),
            self.engine.source().monotonic(),
        );
        let state = persist::to_state(&self.timers, &self.stopwatch, &self.focus, mono, now);
        match store.save(&state) {
            Ok(()) => tracing::debug!("state saved"),
            Err(e) => {
                if !self.state_error_logged {
                    tracing::warn!("could not save state: {e}");
                    self.state_error_logged = true;
                }
            }
        }
    }

    /// Reads both clocks once per frame: detects wall-clock jumps (ADR-0007) and advances the timers.
    fn advance_engines(&mut self) {
        let (now, mono) = (
            self.engine.source().now_utc(),
            self.engine.source().monotonic(),
        );
        if let Some(jump) = self.watch.observe(now, mono) {
            self.timers.on_clock_jump(&jump);
            self.focus.on_clock_jump(&jump);
            let secs = jump.magnitude.as_secs();
            tracing::warn!(kind = ?jump.kind, seconds = secs, "wall clock discontinuity");
            self.dashboard.flash(format!(
                "CLOCK JUMPED {} {:02}:{:02}:{:02} (SLEEP OR TIME CHANGE)",
                if jump.kind == JumpKind::Forward {
                    "FORWARD"
                } else {
                    "BACK"
                },
                secs / 3600,
                (secs % 3600) / 60,
                secs % 60
            ));
            self.mark_state_dirty();
        }
        for e in self.timers.tick(now) {
            tracing::info!(timer = %e.name, missed = e.missed, restarted = e.restarted, "timer elapsed");
            self.mark_state_dirty();
        }
        let focus_cfg = self.focus_settings();
        for e in self.focus.tick(now, &focus_cfg) {
            tracing::info!(phase = ?e.phase, outcome = ?e.outcome, next = ?e.next, "focus phase ended");
            if e.outcome == Outcome::Missed {
                self.dashboard
                    .flash("A FOCUS PHASE ENDED WHILE AWAY (RECORDED AS MISSED, NOT COUNTED)");
            }
            self.mark_state_dirty();
        }
    }

    /// Hot reload: re-reads the themes folder when a file was added, edited or removed.
    fn poll_themes(&mut self, ctx: &Context) {
        let now = Instant::now();
        if now >= self.next_theme_poll {
            self.next_theme_poll = now + THEME_POLL;
            if self.themes.refresh() {
                tracing::info!("themes reloaded");
                self.dashboard
                    .set_themes(self.themes.to_vec(), self.themes.notices().to_vec());
                self.dashboard.flash("THEMES RELOADED");
            }
        }
        // Static displays only repaint once a second or a minute; make sure the poll still happens.
        ctx.request_repaint_after(self.next_theme_poll.saturating_duration_since(now));
    }

    fn mark_dirty(&mut self) {
        self.save_due = Some(Instant::now() + SAVE_DEBOUNCE);
        self.save_error_logged = false;
    }

    fn flush_config(&mut self, force: bool) {
        let Some(due) = self.save_due else { return };
        if !force && Instant::now() < due {
            return;
        }
        self.save_due = None;
        let Some(store) = &self.store else { return };
        match store.save(self.dashboard.config()) {
            Ok(()) => tracing::debug!("config saved"),
            Err(e) => {
                if !self.save_error_logged {
                    tracing::warn!("could not save config: {e}");
                    self.save_error_logged = true;
                }
            }
        }
    }

    fn update_cursor(&mut self, ctx: &Context, now_s: f64, fullscreen: bool) {
        let hide_after = self.dashboard.config().display.hide_cursor_after_secs;
        let idle = now_s - self.last_pointer_move_s;
        let want_hidden =
            fullscreen && hide_after > 0.0 && !self.dashboard.settings_open() && idle > hide_after;
        if want_hidden != self.cursor_hidden {
            ctx.send_viewport_cmd(ViewportCommand::CursorVisible(!want_hidden));
            self.cursor_hidden = want_hidden;
        }
        if fullscreen && hide_after > 0.0 && !want_hidden {
            // Make sure we wake up when the hide deadline passes even if nothing else repaints.
            ctx.request_repaint_after(Duration::from_secs_f64((hide_after - idle).max(0.05)));
        }
    }

    fn plan_next_repaint(&mut self, ctx: &Context, now_s: f64) -> RepaintPlan {
        let cfg = self.dashboard.config();
        // Running timers/stopwatch show seconds even when the clock itself hides them.
        let busy =
            self.timers.any_running() || self.stopwatch.is_running() || self.focus.is_running();
        let tick = if cfg.clock.show_seconds || busy {
            Tick::Second
        } else {
            Tick::Minute
        };
        let mut until_next_tick = self.engine.time_until_next_tick(tick);
        if let Some(w) = self.timers.next_wakeup(self.engine.source().now_utc()) {
            // Wake exactly when the next timer is due (deadlines are not aligned to clock seconds).
            until_next_tick = until_next_tick.min(w + Duration::from_millis(2));
        }
        if let Some(w) = self.focus.next_wakeup(self.engine.source().now_utc()) {
            until_next_tick = until_next_tick.min(w + Duration::from_millis(2));
        }
        let stopwatch_visible =
            self.stopwatch.is_running() && self.dashboard.page() == Page::Stopwatch;
        let plan = repaint::plan(&PolicyInputs {
            profile: cfg.performance.profile,
            animating: self.dashboard.is_animating(),
            show_millis: (cfg.clock.show_millis && cfg.clock.show_seconds) || stopwatch_visible,
            interactive: self.dashboard.settings_open()
                || now_s - self.last_interaction_s < INTERACTIVE_WINDOW_S,
            until_next_tick,
            cap_fps: self.governor.cap_fps(),
        });
        if plan.continuous
            && cfg.performance.profile == focus_config::PerformanceProfile::Dynamic
            && let Some(dt) = self.frame_interval.get()
        {
            self.governor.observe(now_s, dt, plan.target_fps);
        }
        ctx.request_repaint_after(plan.delay);
        plan
    }
}

impl eframe::App for FocusClockApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        let now_s = ctx.input(|i| i.time);
        let fullscreen = ctx.input(|i| i.viewport().fullscreen).unwrap_or(false);

        self.track_input(&ctx, now_s);
        self.track_frame_time(&ctx);

        self.advance_engines();
        self.poll_themes(&ctx);
        let clock = self.engine.snapshot();
        let (now, mono) = (clock.utc, self.engine.source().monotonic());
        let timer_views = self.timers.views(now);
        let stopwatch_view = self.stopwatch.view(mono);
        let world_rows = if self.dashboard.page() == Page::World {
            let cfg = &self.dashboard.config().clock;
            self.world.rows(
                now,
                self.engine.zone(),
                TimeFormat {
                    hour12: matches!(cfg.hour_format, HourFormat::H12),
                    seconds: cfg.show_seconds,
                    millis: false,
                },
            )
        } else {
            Vec::new()
        };
        let focus_cfg = self.focus_settings();
        let focus_view = self.focus.view(now, &focus_cfg);
        // The history walk only happens while the numbers are on screen.
        let focus_stats = if self.dashboard.page() == Page::Focus {
            self.focus.stats(now, self.engine.zone(), &focus_cfg)
        } else {
            FocusStats::default()
        };
        let info = self.render_info(self.last_plan.as_ref());
        let actions = self.dashboard.show(
            ui,
            &FrameContext {
                clock: &clock,
                render: &info,
                fullscreen,
                timers: &timer_views,
                stopwatch: &stopwatch_view,
                world: &world_rows,
                focus: &focus_view,
                focus_stats: &focus_stats,
            },
        );
        for action in actions {
            self.apply(action, &ctx, fullscreen);
        }

        self.update_cursor(&ctx, now_s, fullscreen);
        self.flush_config(false);
        self.flush_state(false);
        for due in [self.save_due, self.state_due].into_iter().flatten() {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        self.last_plan = Some(self.plan_next_repaint(&ctx, now_s));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.dashboard.clear_color()
    }

    fn on_exit(&mut self) {
        self.flush_config(true);
        self.state_due = Some(Instant::now()); // always write the final state on exit
        self.flush_state(true);
        tracing::info!("focus-clock exiting");
    }
}
