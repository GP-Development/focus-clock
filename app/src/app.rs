//! The application shell: the only place that knows about eframe, window commands and persistence.
//!
//! Each frame it (1) reads the clock, (2) lets the UI draw and collect [`UiAction`]s, (3) executes those actions,
//! (4) persists changed configuration (debounced), and (5) schedules the next repaint from the performance policy.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::CreationContext;
use egui::epaint::ClippedShape;
use egui::{Context, FullOutput, Shape, ViewportCommand};
use focus_config::{AppConfig, AppState, ConfigStore, HourFormat, Theme, ThemeCatalog, TomlStore};
use focus_core::{
    ClockEngine, ClockWatch, ClockZone, FocusEngine, FocusSettings, FocusStats, JumpKind, Observer,
    Outcome, SkyReport, Stopwatch, SystemTimeSource, Tick, TimeFormat, TimerSet, WorldClock,
    WorldSpec,
};
use focus_renderer::{PostFrame, PostParams};
use focus_ui::{Dashboard, FrameContext, Page, RenderInfo, UiAction};

use crate::persist;
use crate::repaint::{self, Ema, Governor, INTERACTIVE_WINDOW_S, PolicyInputs, RepaintPlan};

/// Wait this long after the last change before writing the config (collapses slider drags into one write).
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// How often the themes folder is checked for edits (hot reload). A poll of at most 32 `stat` calls.
const THEME_POLL: Duration = Duration::from_secs(2);
/// Length of the page-switch glitch (post-processing, ADR-0011).
const TRANSITION_S: f64 = 0.45;
/// Page-switch glitch progress: `0` at the moment of the switch, `1` once [`TRANSITION_S`] has passed (or if there
/// never was a switch). Total for any input, including a non-finite or future `changed_s`.
fn transition_progress(now_s: f64, changed_s: f64) -> f64 {
    let p = (now_s - changed_s) / TRANSITION_S;
    if p.is_nan() { 1.0 } else { p.clamp(0.0, 1.0) }
}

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
    online: crate::online::Online,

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

    /// eframe's wgpu state; used to mirror texture uploads into the post-processing renderer (ADR-0011).
    render_state: Option<eframe::egui_wgpu::RenderState>,
    /// `true` when [`focus_renderer::register_post`] succeeded.
    post_ready: bool,
    /// Set by `ui()` for the frame being produced; `None` = no post-processing this frame.
    post_params: Option<PostParams>,
    last_page: Page,
    page_changed_s: f64,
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

        let mut post_ready = false;
        let (adapter, backend) = match cc.wgpu_render_state.as_ref() {
            Some(rs) => {
                focus_renderer::register(rs);
                // Always built (cheap, one-off) so the toggle can be flipped at run time without losing textures.
                post_ready = focus_renderer::register_post(rs);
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

        let online = crate::online::Online::start(
            startup.config.stars.online.enabled,
            startup.store.as_ref().map(ConfigStore::dir),
        );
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
            online,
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
            render_state: cc.wgpu_render_state.clone(),
            post_ready,
            post_params: None,
            last_page: Page::Clock,
            page_changed_s: f64::NEG_INFINITY,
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

    /// Whether post-processing is requested and possible (configured, GPU path built).
    fn post_wanted(&self) -> bool {
        self.post_ready && self.dashboard.config().post.enabled
    }

    /// The page-switch glitch is still running (needs continuous frames for its ~0.45 s).
    fn post_transitioning(&self, now_s: f64) -> bool {
        self.post_wanted()
            && self.dashboard.config().post.transitions
            && now_s - self.page_changed_s < TRANSITION_S
    }

    /// Parameters for this frame, or `None` when the frame is drawn the normal way. The Ambient profile
    /// (`full_quality == false`) never post-processes: it exists to spend as little GPU time as possible.
    fn post_params_for(&self, now_s: f64, full_quality: bool) -> Option<PostParams> {
        if !self.post_wanted() || !full_quality {
            return None;
        }
        let c = &self.dashboard.config().post;
        let transition = if c.transitions {
            transition_progress(now_s, self.page_changed_s)
        } else {
            1.0
        };
        Some(PostParams {
            time_s: (now_s % 262_144.0) as f32,
            transition: transition as f32,
            bloom: c.bloom as f32,
            bloom_threshold: c.bloom_threshold as f32,
            curvature: c.curvature as f32,
            aberration: c.aberration as f32,
            saturation: c.saturation as f32,
            contrast: c.contrast as f32,
            brightness: c.brightness as f32,
        })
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
            animating: self.dashboard.is_animating() || self.post_transitioning(now_s),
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

impl FocusClockApp {
    /// The SKY page's data, or `None` when no valid location is configured (ADR-0012).
    fn sky_report(&self, clock: &focus_core::ClockSnapshot) -> Option<SkyReport> {
        let loc = &self.dashboard.config().location;
        if !loc.enabled {
            return None;
        }
        let observer = Observer::new(&loc.name, loc.latitude, loc.longitude)?;
        let cfg = &self.dashboard.config().clock;
        SkyReport::compute(
            clock,
            &observer,
            TimeFormat {
                hour12: matches!(cfg.hour_format, HourFormat::H12),
                seconds: false,
                millis: false,
            },
        )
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
        if let Some(b) = self.online.poll() {
            self.dashboard.set_online_bodies(b);
            ctx.request_repaint();
        }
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
        // Sun/moon maths only runs while the SKY page is on screen and a (manually entered) location is set.
        let sky_report = if self.dashboard.page() == Page::Sky {
            self.sky_report(&clock)
        } else {
            None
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
                sky: sky_report.as_ref(),
                focus: &focus_view,
                focus_stats: &focus_stats,
            },
        );
        for action in actions {
            self.apply(action, &ctx, fullscreen);
        }
        if self.dashboard.page() != self.last_page {
            self.last_page = self.dashboard.page();
            self.page_changed_s = now_s;
        }

        self.update_cursor(&ctx, now_s, fullscreen);
        self.flush_config(false);
        self.flush_state(false);
        for due in [self.save_due, self.state_due].into_iter().flatten() {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        let plan = self.plan_next_repaint(&ctx, now_s);
        self.post_params = self.post_params_for(now_s, plan.full_quality);
        self.last_plan = Some(plan);
    }

    /// Post-processing hook (ADR-0011): runs after egui finished the pass and before eframe paints it.
    ///
    /// Texture deltas are mirrored (cloned) into the private renderer every frame. When post-processing is active,
    /// the frame's shapes are tessellated here and replaced by one full-window callback that renders them offscreen
    /// and composites the result; eframe's own renderer then only draws that single callback.
    fn output_hook(&mut self, ctx: &Context, output: &mut FullOutput) {
        let Some(rs) = &self.render_state else { return };
        if self.post_ready {
            focus_renderer::mirror_textures(rs, output.textures_delta.clone());
        }
        let Some(params) = self.post_params else {
            return;
        };
        let rect = ctx.viewport_rect();
        if !(rect.width() > 0.0 && rect.height() > 0.0) {
            return; // minimised / zero-size: leave the frame as egui produced it
        }
        let jobs = ctx.tessellate(std::mem::take(&mut output.shapes), output.pixels_per_point);
        let frame = PostFrame {
            jobs,
            pixels_per_point: output.pixels_per_point,
            clear: self.dashboard.clear_color(),
        };
        output.shapes.push(ClippedShape {
            clip_rect: rect,
            shape: Shape::Callback(focus_renderer::post_callback(rect, frame, params)),
            transform_after_tessellation: egui::emath::TSTransform::IDENTITY,
        });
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transition_runs_from_zero_to_one() {
        assert_eq!(transition_progress(10.0, 10.0), 0.0);
        assert!((transition_progress(10.0 + TRANSITION_S / 2.0, 10.0) - 0.5).abs() < 1e-9);
        assert!(transition_progress(10.0 + TRANSITION_S, 10.0) > 0.999);
        assert_eq!(transition_progress(1e9, 10.0), 1.0);
    }

    #[test]
    fn transition_is_total() {
        assert_eq!(
            transition_progress(5.0, f64::NEG_INFINITY),
            1.0,
            "no switch yet"
        );
        assert_eq!(transition_progress(5.0, 50.0), 0.0, "clock went backwards");
        assert_eq!(transition_progress(f64::NAN, 1.0), 1.0);
        assert_eq!(transition_progress(f64::INFINITY, f64::INFINITY), 1.0);
    }
}
