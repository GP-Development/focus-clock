//! The stopwatch page: big readout, controls, lap table and recent sessions.

use egui::{Align2, Context, Key, Modifiers, Pos2, Rect, Ui, vec2};
use focus_core::{StopwatchCommand, StopwatchView};

use crate::actions::UiAction;
use crate::fmt;
use crate::style::{UiColors, bold, mono};
use crate::widgets::button::{button_width, flat_button};
use crate::widgets::frame::draw_panel;
use crate::widgets::segments::{SegStyle, draw_run, run_width};

/// Read-only inputs.
#[derive(Debug)]
pub struct StopwatchPanelView<'a> {
    /// The stopwatch reading.
    pub view: &'a StopwatchView,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

/// Page keyboard shortcuts (Space start/pause, L lap, R reset). Call only when no text field has focus.
pub fn handle_keys(ctx: &Context) -> Vec<UiAction> {
    let press = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    let mut out = Vec::new();
    if press(Key::Space) {
        out.push(UiAction::Stopwatch(StopwatchCommand::Toggle));
    }
    if press(Key::L) {
        out.push(UiAction::Stopwatch(StopwatchCommand::Lap));
    }
    if press(Key::R) {
        out.push(UiAction::Stopwatch(StopwatchCommand::Reset));
    }
    out
}

/// Fastest and slowest lap totals' indices by split, if there are at least two laps.
#[must_use]
pub fn best_and_worst(view: &StopwatchView) -> Option<(u32, u32)> {
    if view.laps.len() < 2 {
        return None;
    }
    let best = view.laps.iter().min_by_key(|l| l.split)?;
    let worst = view.laps.iter().max_by_key(|l| l.split)?;
    Some((best.index, worst.index))
}

/// Paints the page; returns the actions triggered by the buttons.
pub fn draw(ui: &mut Ui, rect: Rect, v: &StopwatchPanelView<'_>) -> Vec<UiAction> {
    let (c, u) = (v.colors, v.unit);
    let sw = v.view;
    let mut out = Vec::new();
    let inner = draw_panel(ui.painter(), rect, "STOPWATCH", c, u);

    // ---- readout ----------------------------------------------------------------------------
    let text = fmt::stopwatch(sw.elapsed);
    let read_h = (inner.height() * 0.26).clamp(40.0 * u, 150.0 * u);
    let h = read_h.min(inner.width() * 0.9 / run_width(&text, 1.0).max(0.01));
    let w = run_width(&text, h);
    let lit = if sw.running { c.primary } else { c.secondary };
    draw_run(
        ui.painter(),
        Pos2::new(inner.center().x - w * 0.5, inner.min.y + 6.0 * u),
        h,
        &text,
        if sw.running { 1.0 } else { 0.6 },
        &SegStyle {
            lit,
            glow: c.accent,
            ghost: UiColors::fade(c.grid, 0.35),
            glow_enabled: sw.running,
        },
    );
    let mut y = inner.min.y + h + 18.0 * u;
    let state = if sw.running {
        "RUNNING"
    } else if sw.paused {
        "PAUSED"
    } else {
        "READY"
    };
    ui.painter().text(
        Pos2::new(inner.center().x, y),
        Align2::CENTER_TOP,
        format!("{state} · LAP {}", fmt::stopwatch(sw.current_split)),
        mono(12.0 * u),
        c.secondary,
    );
    y += 26.0 * u;

    // ---- controls ---------------------------------------------------------------------------
    let btn_h = 30.0 * u;
    let start = if sw.running {
        "PAUSE [SPACE]"
    } else if sw.paused {
        "RESUME [SPACE]"
    } else {
        "START [SPACE]"
    };
    let labels = [
        (start, true),
        ("LAP [L]", sw.running),
        ("RESET [R]", sw.running || sw.paused),
    ];
    let widths: Vec<f32> = labels.iter().map(|(l, _)| button_width(ui, l, u)).collect();
    let total: f32 = widths.iter().sum::<f32>() + 10.0 * u * (labels.len() - 1) as f32;
    let mut x = inner.center().x - total * 0.5;
    let cmds = [
        StopwatchCommand::Toggle,
        StopwatchCommand::Lap,
        StopwatchCommand::Reset,
    ];
    for (i, ((label, enabled), w)) in labels.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(Pos2::new(x, y), vec2(*w, btn_h));
        if flat_button(ui, r, ("sw", i), label, *enabled, c, u) {
            out.push(UiAction::Stopwatch(cmds[i]));
        }
        x += w + 10.0 * u;
    }
    y += btn_h + 16.0 * u;

    // ---- lap table (left) and session history (right) -----------------------------------------
    let body = Rect::from_min_max(Pos2::new(inner.min.x, y), inner.max);
    if body.height() < 40.0 * u {
        return out;
    }
    let col_w = (body.width() - 24.0 * u) * 0.5;
    let laps_rect = Rect::from_min_size(body.min, vec2(col_w, body.height()));
    let hist_rect = Rect::from_min_size(
        Pos2::new(body.max.x - col_w, body.min.y),
        vec2(col_w, body.height()),
    );
    draw_laps(ui, laps_rect, sw, c, u);
    let hist_btn_w = button_width(ui, "CLEAR", u);
    if flat_button(
        ui,
        Rect::from_min_size(
            Pos2::new(hist_rect.max.x - hist_btn_w, hist_rect.min.y - 2.0 * u),
            vec2(hist_btn_w, 20.0 * u),
        ),
        "sw_clear",
        "CLEAR",
        !sw.history.is_empty(),
        c,
        u,
    ) {
        out.push(UiAction::Stopwatch(StopwatchCommand::ClearHistory));
    }
    draw_history(ui, hist_rect, sw, c, u);
    out
}

fn draw_laps(ui: &Ui, rect: Rect, sw: &StopwatchView, c: &UiColors, u: f32) {
    let p = ui.painter();
    p.text(rect.min, Align2::LEFT_TOP, "LAPS", bold(11.0 * u), c.accent);
    let row_h = 20.0 * u;
    let max_rows = ((rect.height() - 22.0 * u) / row_h).floor().max(0.0) as usize;
    if sw.laps.is_empty() {
        p.text(
            Pos2::new(rect.min.x, rect.min.y + 24.0 * u),
            Align2::LEFT_TOP,
            "NO LAPS YET",
            mono(11.0 * u),
            UiColors::fade(c.secondary, 0.7),
        );
        return;
    }
    let marks = best_and_worst(sw);
    // Newest first, as stopwatches usually show them.
    for (n, lap) in sw.laps.iter().rev().take(max_rows).enumerate() {
        let y = rect.min.y + 22.0 * u + n as f32 * row_h;
        let color = match marks {
            Some((best, _)) if best == lap.index => c.accent,
            Some((_, worst)) if worst == lap.index => c.warning,
            _ => c.primary,
        };
        p.text(
            Pos2::new(rect.min.x, y),
            Align2::LEFT_TOP,
            format!("#{:<3}", lap.index),
            mono(12.0 * u),
            c.secondary,
        );
        p.text(
            Pos2::new(rect.min.x + 56.0 * u, y),
            Align2::LEFT_TOP,
            fmt::stopwatch(lap.split),
            bold(12.0 * u),
            color,
        );
        p.text(
            Pos2::new(rect.max.x, y),
            Align2::RIGHT_TOP,
            fmt::stopwatch(lap.total),
            mono(12.0 * u),
            c.secondary,
        );
    }
}

fn draw_history(ui: &Ui, rect: Rect, sw: &StopwatchView, c: &UiColors, u: f32) {
    let p = ui.painter();
    p.text(
        rect.min,
        Align2::LEFT_TOP,
        "RECENT SESSIONS",
        bold(11.0 * u),
        c.accent,
    );
    let row_h = 20.0 * u;
    let max_rows = ((rect.height() - 22.0 * u) / row_h).floor().max(0.0) as usize;
    if sw.history.is_empty() {
        p.text(
            Pos2::new(rect.min.x, rect.min.y + 24.0 * u),
            Align2::LEFT_TOP,
            "RESET A RUN TO KEEP IT HERE",
            mono(11.0 * u),
            UiColors::fade(c.secondary, 0.7),
        );
        return;
    }
    for (n, s) in sw.history.iter().rev().take(max_rows).enumerate() {
        let y = rect.min.y + 22.0 * u + n as f32 * row_h;
        p.text(
            Pos2::new(rect.min.x, y),
            Align2::LEFT_TOP,
            fmt::stopwatch(s.total),
            bold(12.0 * u),
            c.primary,
        );
        p.text(
            Pos2::new(rect.max.x, y),
            Align2::RIGHT_TOP,
            format!("{} LAP{}", s.laps, if s.laps == 1 { "" } else { "S" }),
            mono(12.0 * u),
            c.secondary,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use focus_core::Lap;
    use std::time::Duration;

    fn view(splits: &[u64]) -> StopwatchView {
        let mut total = Duration::ZERO;
        StopwatchView {
            elapsed: Duration::ZERO,
            running: true,
            paused: false,
            current_split: Duration::ZERO,
            laps: splits
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    total += Duration::from_millis(*s);
                    Lap {
                        index: u32::try_from(i + 1).unwrap(),
                        split: Duration::from_millis(*s),
                        total,
                    }
                })
                .collect(),
            history: vec![],
        }
    }

    #[test]
    fn best_and_worst_laps() {
        assert_eq!(best_and_worst(&view(&[])), None);
        assert_eq!(best_and_worst(&view(&[100])), None);
        assert_eq!(best_and_worst(&view(&[300, 100, 500, 200])), Some((2, 3)));
    }
}
