//! The focus page (Pomodoro): phase, big countdown, cycle dots, controls, today's goal, week chart and recent
//! sessions — plus the distraction-free "zen" presentation, which shows only the countdown.

use egui::{Align2, Context, Key, Modifiers, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};
use focus_core::{
    FocusCommand, FocusPhase, FocusStats, FocusStatus, FocusView, Outcome, focus::WEEK_DAYS,
};

use crate::actions::UiAction;
use crate::fmt;
use crate::style::{UiColors, bold, mono};
use crate::widgets::button::{button_width, flat_button};
use crate::widgets::frame::draw_panel;
use crate::widgets::segments::{SegStyle, draw_run, run_width};

/// Read-only inputs.
#[derive(Debug)]
pub struct FocusPanelView<'a> {
    /// Engine state for this frame.
    pub view: &'a FocusView,
    /// Statistics derived from the history (only filled while this page is visible).
    pub stats: &'a FocusStats,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
    /// `0..=1` pulse for the "waiting" state (constant when animation is off).
    pub pulse: f32,
    /// Distraction-free presentation: nothing but the countdown.
    pub zen: bool,
}

/// What the page asks of the dashboard.
#[derive(Debug, Default)]
pub struct FocusOutput {
    /// Commands for the shell.
    pub actions: Vec<UiAction>,
    /// The user asked to enter/leave the distraction-free view.
    pub toggle_zen: bool,
}

/// Page keyboard shortcuts: `Space` start/pause/resume, `N` skip to the next phase, `R` stop, `Z` zen view.
/// Call only when no text field has focus.
pub fn handle_keys(ctx: &Context) -> FocusOutput {
    let press = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let mut out = FocusOutput::default();
    if press(Key::Space) {
        out.actions.push(UiAction::Focus(FocusCommand::Toggle));
    }
    if press(Key::N) {
        out.actions.push(UiAction::Focus(FocusCommand::Skip));
    }
    if press(Key::R) {
        out.actions.push(UiAction::Focus(FocusCommand::Stop));
    }
    if press(Key::Z) {
        out.toggle_zen = true;
    }
    out
}

/// Label for the start/pause button given the engine status.
#[must_use]
pub fn toggle_label(status: FocusStatus) -> &'static str {
    match status {
        FocusStatus::Idle => "START [SPACE]",
        FocusStatus::Running => "PAUSE [SPACE]",
        FocusStatus::Paused => "RESUME [SPACE]",
        FocusStatus::Waiting => "BEGIN NEXT [SPACE]",
    }
}

/// Headline for the current state, e.g. `FOCUS`, `SHORT BREAK · PAUSED`, `READY`.
#[must_use]
pub fn headline(view: &FocusView) -> String {
    match (view.status, view.phase) {
        (FocusStatus::Idle, _) => "READY".to_owned(),
        (FocusStatus::Waiting, _) => {
            if view.next == FocusPhase::Focus {
                "BREAK OVER".to_owned()
            } else {
                "FOCUS COMPLETE".to_owned()
            }
        }
        (FocusStatus::Paused, Some(p)) => format!("{} · PAUSED", p.label()),
        (_, Some(p)) => p.label().to_owned(),
        (_, None) => "READY".to_owned(),
    }
}

/// The line under the headline: what comes next or how to proceed.
#[must_use]
pub fn subline(view: &FocusView) -> String {
    match view.status {
        FocusStatus::Idle => format!("PRESS SPACE TO START {}", view.next.label()),
        FocusStatus::Waiting => format!("PRESS SPACE TO START {}", view.next.label()),
        FocusStatus::Running | FocusStatus::Paused => match view.phase {
            Some(FocusPhase::Focus) => {
                format!("SESSION {} OF {}", view.cycle_position, view.cycle_len)
            }
            Some(FocusPhase::ShortBreak) => "REST".to_owned(),
            Some(FocusPhase::LongBreak) => "CYCLE COMPLETE · LONG REST".to_owned(),
            None => String::new(),
        },
    }
}

/// Cycle dots, e.g. `●●○○` — filled for focus sessions finished in this cycle.
#[must_use]
pub fn cycle_dots(view: &FocusView) -> String {
    let done = match (view.status, view.phase) {
        (FocusStatus::Running | FocusStatus::Paused, Some(FocusPhase::Focus)) => {
            view.cycle_position.saturating_sub(1)
        }
        (FocusStatus::Running | FocusStatus::Paused, Some(FocusPhase::LongBreak)) => view.cycle_len,
        (FocusStatus::Running | FocusStatus::Paused, Some(FocusPhase::ShortBreak)) => {
            view.cycle_position
        }
        (FocusStatus::Waiting, _) => {
            if view.next == FocusPhase::Focus {
                view.cycle_position.saturating_sub(1)
            } else {
                view.cycle_position
            }
        }
        _ => view.cycle_position.saturating_sub(1),
    }
    .min(view.cycle_len);
    (0..view.cycle_len)
        .map(|i| if i < done { "●" } else { "○" })
        .collect::<Vec<_>>()
        .join(" ")
}

/// `1 SESSION` / `2 SESSIONS`.
#[must_use]
pub fn sessions_text(n: u32) -> String {
    format!("{n} SESSION{}", if n == 1 { "" } else { "S" })
}

/// `3 / 4` style progress to the daily goal, or just the count when no goal is set.
#[must_use]
pub fn goal_text(stats: &FocusStats) -> String {
    if stats.goal == 0 {
        sessions_text(stats.today_sessions)
    } else if stats.today_sessions >= stats.goal {
        format!("{} / {}  GOAL REACHED", stats.today_sessions, stats.goal)
    } else {
        format!("{} / {}", stats.today_sessions, stats.goal)
    }
}

/// `1h 25m` / `42m` for focus totals.
#[must_use]
pub fn minutes_text(d: std::time::Duration) -> String {
    let m = d.as_secs() / 60;
    if m >= 60 {
        format!("{}H {:02}M", m / 60, m % 60)
    } else {
        format!("{m}M")
    }
}

fn phase_color(view: &FocusView, c: &UiColors) -> egui::Color32 {
    match view.phase {
        Some(p) if p.is_break() => c.accent,
        Some(_) => c.primary,
        None => c.secondary,
    }
}

fn draw_readout(ui: &Ui, area: Rect, v: &FocusPanelView<'_>, max_h: f32) -> f32 {
    let (c, view) = (v.colors, v.view);
    let text = fmt::countdown(match view.status {
        FocusStatus::Idle | FocusStatus::Waiting => view.planned,
        _ => view.remaining,
    });
    let h = max_h.min(area.width() * 0.9 / run_width(&text, 1.0).max(0.01));
    let w = run_width(&text, h);
    let running = view.status == FocusStatus::Running;
    let waiting = view.status == FocusStatus::Waiting;
    let lit = if waiting {
        UiColors::mix(c.primary, c.warning, v.pulse)
    } else {
        phase_color(view, c)
    };
    draw_run(
        ui.painter(),
        Pos2::new(area.center().x - w * 0.5, area.min.y),
        h,
        &text,
        if running || waiting { 1.0 } else { 0.6 },
        &SegStyle {
            lit,
            glow: c.accent,
            ghost: UiColors::fade(c.grid, 0.35),
            glow_enabled: running || waiting,
        },
    );
    h
}

fn draw_progress(ui: &Ui, rect: Rect, fraction: f64, color: egui::Color32, c: &UiColors) {
    let p = ui.painter();
    p.rect_filled(rect, 0.0, UiColors::fade(c.grid, 0.4));
    let filled = Rect::from_min_size(
        rect.min,
        vec2(rect.width() * fraction as f32, rect.height()),
    );
    p.rect_filled(filled, 0.0, color);
    p.rect_stroke(rect, 0.0, Stroke::new(1.0, c.grid), StrokeKind::Inside);
}

/// Paints the page (normal or zen); returns what the user asked for.
pub fn draw(ui: &mut Ui, rect: Rect, v: &FocusPanelView<'_>) -> FocusOutput {
    if v.zen {
        draw_zen(ui, rect, v)
    } else {
        draw_normal(ui, rect, v)
    }
}

fn draw_zen(ui: &mut Ui, rect: Rect, v: &FocusPanelView<'_>) -> FocusOutput {
    let (c, u, view) = (v.colors, v.unit, v.view);
    let p = ui.painter().clone();
    let cx = rect.center().x;
    let headline_h = 40.0 * u;
    let read_h = (rect.height() * 0.42).clamp(60.0 * u, 360.0 * u);
    let content_h = headline_h + read_h + 90.0 * u;
    let top = rect.center().y - content_h * 0.5;

    p.text(
        Pos2::new(cx, top),
        Align2::CENTER_TOP,
        headline(view),
        bold(26.0 * u),
        if view.status == FocusStatus::Waiting {
            UiColors::mix(c.primary, c.warning, v.pulse)
        } else {
            phase_color(view, c)
        },
    );
    let area = Rect::from_min_size(
        Pos2::new(rect.min.x, top + headline_h),
        vec2(rect.width(), read_h),
    );
    let h = draw_readout(ui, area, v, read_h);
    let mut y = top + headline_h + h + 28.0 * u;
    let bar_w = (rect.width() * 0.5).min(700.0 * u);
    draw_progress(
        ui,
        Rect::from_center_size(Pos2::new(cx, y), vec2(bar_w, 8.0 * u)),
        view.fraction,
        phase_color(view, c),
        c,
    );
    y += 26.0 * u;
    p.text(
        Pos2::new(cx, y),
        Align2::CENTER_TOP,
        cycle_dots(view),
        mono(18.0 * u),
        c.secondary,
    );
    p.text(
        Pos2::new(cx, rect.max.y - 6.0 * u),
        Align2::CENTER_BOTTOM,
        "SPACE START/PAUSE   N SKIP   R STOP   Z OR ESC LEAVE THIS VIEW",
        mono(11.0 * u),
        UiColors::fade(c.secondary, 0.55),
    );
    // Keys keep working in zen mode; the page-level handler already collects them.
    FocusOutput::default()
}

fn draw_normal(ui: &mut Ui, rect: Rect, v: &FocusPanelView<'_>) -> FocusOutput {
    let (c, u, view, stats) = (v.colors, v.unit, v.view, v.stats);
    let mut out = FocusOutput::default();
    let inner = draw_panel(ui.painter(), rect, "FOCUS", c, u);
    let p = ui.painter().clone();
    let cx = inner.center().x;

    // ---- headline, countdown, progress ---------------------------------------------------------
    let mut y = inner.min.y + 2.0 * u;
    p.text(
        Pos2::new(cx, y),
        Align2::CENTER_TOP,
        headline(view),
        bold(20.0 * u),
        if view.status == FocusStatus::Waiting {
            UiColors::mix(c.primary, c.warning, v.pulse)
        } else {
            phase_color(view, c)
        },
    );
    y += 30.0 * u;
    let read_max = (inner.height() * 0.24).clamp(40.0 * u, 130.0 * u);
    let h = draw_readout(
        ui,
        Rect::from_min_size(Pos2::new(inner.min.x, y), vec2(inner.width(), read_max)),
        v,
        read_max,
    );
    y += h + 12.0 * u;
    let bar_w = (inner.width() * 0.6).min(560.0 * u);
    draw_progress(
        ui,
        Rect::from_center_size(Pos2::new(cx, y + 4.0 * u), vec2(bar_w, 8.0 * u)),
        view.fraction,
        phase_color(view, c),
        c,
    );
    y += 20.0 * u;
    p.text(
        Pos2::new(cx, y),
        Align2::CENTER_TOP,
        format!("{}   ·   {}", cycle_dots(view), subline(view)),
        mono(12.0 * u),
        c.secondary,
    );
    y += 26.0 * u;

    // ---- controls ------------------------------------------------------------------------------
    let active = matches!(view.status, FocusStatus::Running | FocusStatus::Paused);
    let skippable = active || view.status == FocusStatus::Waiting;
    let labels = [
        (toggle_label(view.status), true),
        ("SKIP [N]", skippable),
        ("STOP [R]", skippable),
        ("ZEN VIEW [Z]", true),
    ];
    let btn_h = 30.0 * u;
    let widths: Vec<f32> = labels.iter().map(|(l, _)| button_width(ui, l, u)).collect();
    let total: f32 = widths.iter().sum::<f32>() + 10.0 * u * (labels.len() - 1) as f32;
    let mut x = cx - total * 0.5;
    for (i, ((label, enabled), w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, y), vec2(*w, btn_h));
        if flat_button(ui, r, ("focus_btn", i), label, *enabled, c, u) {
            match i {
                0 => out.actions.push(UiAction::Focus(FocusCommand::Toggle)),
                1 => out.actions.push(UiAction::Focus(FocusCommand::Skip)),
                2 => out.actions.push(UiAction::Focus(FocusCommand::Stop)),
                _ => out.toggle_zen = true,
            }
        }
        x += w + 10.0 * u;
    }
    y += btn_h + 18.0 * u;

    // ---- statistics (left) and recent sessions (right) ------------------------------------------
    let body = Rect::from_min_max(Pos2::new(inner.min.x, y), inner.max);
    if body.height() < 60.0 * u {
        return out;
    }
    let col_w = (body.width() - 24.0 * u) * 0.5;
    let stats_rect = Rect::from_min_size(body.min, vec2(col_w, body.height()));
    let recent_rect = Rect::from_min_size(
        Pos2::new(body.max.x - col_w, body.min.y),
        vec2(col_w, body.height()),
    );
    draw_stats(ui, stats_rect, v, stats);
    let clear_w = button_width(ui, "CLEAR", u);
    if flat_button(
        ui,
        Rect::from_min_size(
            Pos2::new(recent_rect.max.x - clear_w, recent_rect.min.y - 2.0 * u),
            vec2(clear_w, 20.0 * u),
        ),
        "focus_clear",
        "CLEAR",
        stats.total_sessions > 0 || !stats.recent.is_empty(),
        c,
        u,
    ) {
        out.actions
            .push(UiAction::Focus(FocusCommand::ClearHistory));
    }
    draw_recent(ui, recent_rect, stats, c, u);
    out
}

fn draw_stats(ui: &Ui, rect: Rect, v: &FocusPanelView<'_>, s: &FocusStats) {
    let (c, u) = (v.colors, v.unit);
    let p = ui.painter();
    p.text(
        rect.min,
        Align2::LEFT_TOP,
        "TODAY",
        bold(11.0 * u),
        c.accent,
    );
    let rows = [
        ("SESSIONS", goal_text(s)),
        ("FOCUS TIME", minutes_text(s.today_focus)),
        (
            "STREAK",
            format!(
                "{} DAY{}",
                s.streak_days,
                if s.streak_days == 1 { "" } else { "S" }
            ),
        ),
        (
            "ALL TIME",
            format!(
                "{} SESSIONS · {}",
                s.total_sessions,
                minutes_text(s.total_focus)
            ),
        ),
    ];
    let row_h = 20.0 * u;
    let mut y = rect.min.y + 22.0 * u;
    for (label, value) in rows {
        if y + row_h > rect.max.y {
            return;
        }
        p.text(
            Pos2::new(rect.min.x, y),
            Align2::LEFT_TOP,
            label,
            mono(12.0 * u),
            c.secondary,
        );
        let reached = label == "SESSIONS" && s.goal > 0 && s.today_sessions >= s.goal;
        p.text(
            Pos2::new(rect.max.x, y),
            Align2::RIGHT_TOP,
            value,
            bold(12.0 * u),
            if reached { c.accent } else { c.primary },
        );
        y += row_h;
    }
    // Last seven days as small bars; today is the rightmost and highlighted.
    y += 8.0 * u;
    let chart_h = (rect.max.y - y - 18.0 * u).min(54.0 * u);
    if chart_h < 14.0 * u {
        return;
    }
    let peak = s.week.iter().copied().max().unwrap_or(0).max(1);
    let slot = rect.width() / WEEK_DAYS as f32;
    for (i, n) in s.week.iter().enumerate() {
        let x0 = rect.min.x + slot * i as f32;
        let bar_w = slot * 0.6;
        let frac = *n as f32 / peak as f32;
        let bar_h = (chart_h * frac).max(if *n > 0 { 2.0 } else { 0.0 });
        let base = y + chart_h;
        let today = i == WEEK_DAYS - 1;
        let bar = Rect::from_min_max(
            Pos2::new(x0 + (slot - bar_w) * 0.5, base - bar_h),
            Pos2::new(x0 + (slot + bar_w) * 0.5, base),
        );
        p.rect_filled(
            bar,
            0.0,
            if today {
                c.accent
            } else {
                UiColors::fade(c.primary, 0.6)
            },
        );
        p.line_segment(
            [Pos2::new(x0, base), Pos2::new(x0 + slot, base)],
            Stroke::new(1.0, c.grid),
        );
        p.text(
            Pos2::new(x0 + slot * 0.5, base + 3.0 * u),
            Align2::CENTER_TOP,
            if today {
                "TODAY".to_owned()
            } else {
                format!("-{}", WEEK_DAYS - 1 - i)
            },
            mono(9.0 * u),
            c.secondary,
        );
        if *n > 0 {
            p.text(
                Pos2::new(x0 + slot * 0.5, bar.min.y - 2.0 * u),
                Align2::CENTER_BOTTOM,
                n.to_string(),
                mono(9.0 * u),
                c.primary,
            );
        }
    }
}

fn draw_recent(ui: &Ui, rect: Rect, s: &FocusStats, c: &UiColors, u: f32) {
    let p = ui.painter();
    p.text(
        rect.min,
        Align2::LEFT_TOP,
        "RECENT",
        bold(11.0 * u),
        c.accent,
    );
    if s.recent.is_empty() {
        p.text(
            Pos2::new(rect.min.x, rect.min.y + 24.0 * u),
            Align2::LEFT_TOP,
            "NO SESSIONS YET",
            mono(11.0 * u),
            UiColors::fade(c.secondary, 0.7),
        );
        return;
    }
    let row_h = 20.0 * u;
    let max_rows = ((rect.height() - 22.0 * u) / row_h).floor().max(0.0) as usize;
    for (n, r) in s.recent.iter().take(max_rows).enumerate() {
        let y = rect.min.y + 22.0 * u + n as f32 * row_h;
        let color = match (r.phase, r.outcome) {
            (_, Outcome::Missed) => c.warning,
            (FocusPhase::Focus, Outcome::Completed) => c.primary,
            (_, Outcome::Completed) => c.accent,
            _ => c.secondary,
        };
        p.text(
            Pos2::new(rect.min.x, y),
            Align2::LEFT_TOP,
            &r.when,
            mono(12.0 * u),
            c.secondary,
        );
        p.text(
            Pos2::new(rect.min.x + 104.0 * u, y),
            Align2::LEFT_TOP,
            r.phase.label(),
            bold(12.0 * u),
            color,
        );
        p.text(
            Pos2::new(rect.max.x, y),
            Align2::RIGHT_TOP,
            format!("{}  {}", r.outcome.label(), minutes_text(r.actual)),
            mono(12.0 * u),
            c.secondary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use focus_core::{FocusEngine, FocusSettings, ManualTimeSource, TimeSource};
    use std::time::Duration;

    fn view_after(
        f: impl FnOnce(&mut FocusEngine, &ManualTimeSource, &FocusSettings),
    ) -> FocusView {
        let (c, mut e, cfg) = (
            ManualTimeSource::new("2026-03-02T09:00:00Z".parse().unwrap()),
            FocusEngine::new(),
            FocusSettings::default(),
        );
        f(&mut e, &c, &cfg);
        e.view(c.now_utc(), &cfg)
    }

    #[test]
    fn headlines_and_toggle_labels_follow_the_state() {
        let idle = view_after(|_, _, _| {});
        assert_eq!(headline(&idle), "READY");
        assert_eq!(toggle_label(idle.status), "START [SPACE]");
        assert_eq!(subline(&idle), "PRESS SPACE TO START FOCUS");

        let running = view_after(|e, c, cfg| {
            e.apply(FocusCommand::Toggle, c.now_utc(), cfg);
        });
        assert_eq!(headline(&running), "FOCUS");
        assert_eq!(subline(&running), "SESSION 1 OF 4");
        assert_eq!(toggle_label(running.status), "PAUSE [SPACE]");

        let paused = view_after(|e, c, cfg| {
            e.apply(FocusCommand::Toggle, c.now_utc(), cfg);
            e.apply(FocusCommand::Toggle, c.now_utc(), cfg);
        });
        assert_eq!(headline(&paused), "FOCUS · PAUSED");
        assert_eq!(toggle_label(paused.status), "RESUME [SPACE]");

        let waiting = view_after(|e, c, cfg| {
            e.apply(FocusCommand::Toggle, c.now_utc(), cfg);
            c.advance(Duration::from_secs(25 * 60));
            e.tick(c.now_utc(), cfg);
        });
        assert_eq!(headline(&waiting), "FOCUS COMPLETE");
        assert_eq!(subline(&waiting), "PRESS SPACE TO START SHORT BREAK");
    }

    #[test]
    fn cycle_dots_fill_as_sessions_complete() {
        assert_eq!(cycle_dots(&view_after(|_, _, _| {})), "○ ○ ○ ○");
        let mid = view_after(|e, c, cfg| {
            e.apply(FocusCommand::Toggle, c.now_utc(), cfg);
            c.advance(Duration::from_secs(25 * 60));
            e.tick(c.now_utc(), cfg);
            e.apply(FocusCommand::Toggle, c.now_utc(), cfg); // short break after session 1
        });
        assert_eq!(cycle_dots(&mid), "● ○ ○ ○");
    }

    #[test]
    fn goal_and_minutes_text() {
        let mut s = FocusStats {
            goal: 4,
            today_sessions: 2,
            ..FocusStats::default()
        };
        assert_eq!(goal_text(&s), "2 / 4");
        s.today_sessions = 4;
        assert_eq!(goal_text(&s), "4 / 4  GOAL REACHED");
        s.goal = 0;
        assert_eq!(goal_text(&s), "4 SESSIONS");
        s.today_sessions = 1;
        assert_eq!(goal_text(&s), "1 SESSION");
        assert_eq!(minutes_text(Duration::from_secs(42 * 60 + 59)), "42M");
        assert_eq!(minutes_text(Duration::from_secs(85 * 60)), "1H 25M");
    }
}
