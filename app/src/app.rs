//! The application shell: the only place that knows about eframe, window commands and persistence.
//!
//! Each frame it (1) reads the clock, (2) lets the UI draw and collect [`UiAction`]s, (3) executes those actions,
//! (4) persists changed configuration (debounced), and (5) schedules the next repaint from the performance policy.

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::CreationContext;
use egui::{Context, ViewportCommand};
use focus_config::{AppConfig, ConfigStore, Theme};
use focus_core::{ClockEngine, ClockZone, SystemTimeSource, Tick};
use focus_ui::{Dashboard, FrameContext, RenderInfo, UiAction};

use crate::repaint::{self, Ema, Governor, INTERACTIVE_WINDOW_S, PolicyInputs, RepaintPlan};

/// Wait this long after the last change before writing the config (collapses slider drags into one write).
const SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// How often the OS time-zone name is re-read (it can change while running).
const ZONE_POLL_S: f64 = 30.0;

/// Everything `main` resolved before the window exists.
#[derive(Debug)]
pub struct Startup {
    /// Validated configuration.
    pub config: AppConfig,
    /// Notice to show in the settings overlay (config recovery), if any.
    pub notice: Option<String>,
    /// Where to persist changes; `None` if no safe directory exists (settings then live in memory only).
    pub store: Option<ConfigStore>,
}

/// The eframe application.
pub struct FocusClockApp {
    engine: ClockEngine,
    dashboard: Dashboard,
    store: Option<ConfigStore>,
    save_due: Option<Instant>,
    save_error_logged: bool,

    frame_interval: Ema,
    governor: Governor,
    last_plan: Option<RepaintPlan>,
    adapter: String,
    backend: String,

    last_interaction_s: f64,
    last_pointer_move_s: f64,
    cursor_hidden: bool,
    last_zone_poll_s: f64,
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
        let theme = Theme::resolve(&startup.config.theme);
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

        let mut engine = ClockEngine::new(Arc::new(SystemTimeSource::new()), ClockZone::System);
        engine.set_system_zone_name(focus_platform::system_timezone_name());

        Self {
            engine,
            dashboard: Dashboard::new(startup.config, theme, startup.notice),
            store: startup.store,
            save_due: None,
            save_error_logged: false,
            frame_interval: Ema::default(),
            governor: Governor::default(),
            last_plan: None,
            adapter,
            backend,
            last_interaction_s: f64::NEG_INFINITY,
            last_pointer_move_s: 0.0,
            cursor_hidden: false,
            last_zone_poll_s: 0.0,
        }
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
        match action {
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
        let tick = if cfg.clock.show_seconds {
            Tick::Second
        } else {
            Tick::Minute
        };
        let plan = repaint::plan(&PolicyInputs {
            profile: cfg.performance.profile,
            animating: self.dashboard.is_animating(),
            show_millis: cfg.clock.show_millis && cfg.clock.show_seconds,
            interactive: self.dashboard.settings_open()
                || now_s - self.last_interaction_s < INTERACTIVE_WINDOW_S,
            until_next_tick: self.engine.time_until_next_tick(tick),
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

        if now_s - self.last_zone_poll_s > ZONE_POLL_S {
            self.last_zone_poll_s = now_s;
            self.engine
                .set_system_zone_name(focus_platform::system_timezone_name());
        }

        let clock = self.engine.snapshot();
        let info = self.render_info(self.last_plan.as_ref());
        let actions = self.dashboard.show(
            ui,
            &FrameContext {
                clock: &clock,
                render: &info,
                fullscreen,
            },
        );
        for action in actions {
            self.apply(action, &ctx, fullscreen);
        }

        self.update_cursor(&ctx, now_s, fullscreen);
        self.flush_config(false);
        if let Some(due) = self.save_due {
            ctx.request_repaint_after(due.saturating_duration_since(Instant::now()));
        }
        self.last_plan = Some(self.plan_next_repaint(&ctx, now_s));
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        self.dashboard.clear_color()
    }

    fn on_exit(&mut self) {
        self.flush_config(true);
        tracing::info!("focus-clock exiting");
    }
}
