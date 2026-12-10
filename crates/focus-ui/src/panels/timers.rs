//! The timers page: list, per-timer controls, preset chips and the "new timer" form.
//!
//! Security/robustness: text typed here is bounded (`char_limit`) and parsed by
//! [`focus_core::parse_duration`], which is total and size-limited; the UI never trusts a timer id it did not get
//! from a [`TimerView`] this frame, and the core re-validates every command anyway.

use std::time::Duration;

use egui::{Align2, Context, Id, Key, Modifiers, Pos2, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use focus_config::TimerPreset;
use focus_core::timer::MAX_NAME_CHARS;
use focus_core::{Repeat, TimerCommand, TimerId, TimerStatus, TimerView, parse_duration};

use crate::actions::UiAction;
use crate::fmt;
use crate::style::{UiColors, bold, mono};
use crate::widgets::button::{button_width, flat_button};
use crate::widgets::frame::draw_panel;
use crate::widgets::segments::{SegStyle, draw_run, run_width};

/// UI-only state of the page (never persisted).
#[derive(Debug, Default)]
pub struct TimersState {
    /// The highlighted timer.
    pub selected: Option<TimerId>,
    /// Text in the "name" field.
    pub name: String,
    /// Text in the "duration" field.
    pub duration: String,
    /// Whether new timers repeat forever.
    pub repeat_forever: bool,
    /// Last form validation message.
    pub error: Option<String>,
    /// Move keyboard focus to the name field on the next frame.
    pub focus_name: bool,
}

/// Read-only inputs.
#[derive(Debug)]
pub struct TimersView<'a> {
    /// Timers to show.
    pub timers: &'a [TimerView],
    /// Configured presets.
    pub presets: &'a [TimerPreset],
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
    /// `0..=1` pulse used for elapsed timers (constant when animation is off).
    pub pulse: f32,
}

fn preset_duration(p: &TimerPreset) -> Duration {
    Duration::from_secs(p.seconds)
}

fn status_label(t: &TimerView) -> String {
    let base = match t.status {
        TimerStatus::Idle => format!("READY · {}", fmt::countdown(t.duration)),
        TimerStatus::Running => format!("RUNNING · OF {}", fmt::countdown(t.duration)),
        TimerStatus::Paused => format!("PAUSED · OF {}", fmt::countdown(t.duration)),
        TimerStatus::Elapsed { missed: false } => "ELAPSED".to_owned(),
        TimerStatus::Elapsed { missed: true } => "MISSED WHILE AWAY".to_owned(),
    };
    match t.repeat {
        Repeat::Once => base,
        Repeat::Forever => format!("{base} · REPEATS ∞"),
        Repeat::Times(n) => format!("{base} · REPEAT {}/{n}", t.repeats_done.min(n)),
    }
}

/// The command a primary-action press (button or Space) issues for this timer.
#[must_use]
pub fn primary_command(t: &TimerView) -> TimerCommand {
    match t.status {
        TimerStatus::Idle => TimerCommand::Start(t.id),
        TimerStatus::Running => TimerCommand::Pause(t.id),
        TimerStatus::Paused => TimerCommand::Resume(t.id),
        TimerStatus::Elapsed { .. } => TimerCommand::Acknowledge(t.id),
    }
}

fn primary_label(t: &TimerView) -> &'static str {
    match t.status {
        TimerStatus::Idle => "START",
        TimerStatus::Running => "PAUSE",
        TimerStatus::Paused => "RESUME",
        TimerStatus::Elapsed { .. } => "DISMISS",
    }
}

/// Keeps `state.selected` pointing at an existing timer (or the first one).
pub fn normalise_selection(state: &mut TimersState, timers: &[TimerView]) {
    let valid = state
        .selected
        .is_some_and(|id| timers.iter().any(|t| t.id == id));
    if !valid {
        state.selected = timers.first().map(|t| t.id);
    }
}

fn selected_index(state: &TimersState, timers: &[TimerView]) -> Option<usize> {
    state
        .selected
        .and_then(|id| timers.iter().position(|t| t.id == id))
}

/// Page keyboard shortcuts. Call only when no text field has focus.
pub fn handle_keys(
    ctx: &Context,
    state: &mut TimersState,
    timers: &[TimerView],
    presets: &[TimerPreset],
) -> Vec<UiAction> {
    let mut out = Vec::new();
    let press = |key: Key| ctx.input_mut(|i| i.consume_key(Modifiers::NONE, key));
    normalise_selection(state, timers);
    let idx = selected_index(state, timers);

    if press(Key::ArrowDown)
        && let Some(i) = idx
    {
        state.selected = timers.get((i + 1).min(timers.len() - 1)).map(|t| t.id);
    }
    if press(Key::ArrowUp)
        && let Some(i) = idx
    {
        state.selected = timers.get(i.saturating_sub(1)).map(|t| t.id);
    }
    if let Some(t) = idx.and_then(|i| timers.get(i)) {
        if press(Key::Space) {
            out.push(UiAction::Timer(primary_command(t)));
        }
        if press(Key::R) {
            out.push(UiAction::Timer(TimerCommand::Reset(t.id)));
        }
        if press(Key::Delete) || press(Key::Backspace) {
            out.push(UiAction::Timer(TimerCommand::Remove(t.id)));
        }
    }
    if press(Key::N) {
        state.focus_name = true;
    }
    for (i, key) in [
        Key::Num1,
        Key::Num2,
        Key::Num3,
        Key::Num4,
        Key::Num5,
        Key::Num6,
        Key::Num7,
        Key::Num8,
        Key::Num9,
    ]
    .into_iter()
    .enumerate()
    {
        if press(key)
            && let Some(p) = presets.get(i)
        {
            out.push(UiAction::Timer(TimerCommand::AddAndStart {
                name: p.name.clone(),
                duration: preset_duration(p),
                repeat: Repeat::Once,
            }));
        }
    }
    out
}

/// Paints the page into `rect` and returns the actions the user triggered with the mouse or the form.
pub fn draw(ui: &mut Ui, rect: Rect, state: &mut TimersState, v: &TimersView<'_>) -> Vec<UiAction> {
    let (c, u) = (v.colors, v.unit);
    let mut out = Vec::new();
    let inner = draw_panel(ui.painter(), rect, "TIMERS", c, u);
    normalise_selection(state, v.timers);

    let form_h = 30.0 * u;
    let chips_h = 26.0 * u;
    let msg_h = 18.0 * u;
    let footer_h = chips_h + form_h + msg_h + 18.0 * u;
    let list = Rect::from_min_max(
        inner.min,
        Pos2::new(inner.max.x, (inner.max.y - footer_h).max(inner.min.y)),
    );
    draw_list(ui, list, state, v, &mut out);

    // ---- footer: preset chips, form, message --------------------------------------------------
    let mut y = list.max.y + 6.0 * u;
    let mut x = inner.min.x;
    for (i, p) in v.presets.iter().take(9).enumerate() {
        let label = format!(
            "[{}] {} {}",
            i + 1,
            p.name,
            fmt::countdown(preset_duration(p))
        );
        let w = button_width(ui, &label, u);
        if x + w > inner.max.x {
            break;
        }
        let r = Rect::from_min_size(Pos2::new(x, y), vec2(w, chips_h));
        if flat_button(ui, r, ("preset", i), &label, true, c, u) {
            out.push(UiAction::Timer(TimerCommand::AddAndStart {
                name: p.name.clone(),
                duration: preset_duration(p),
                repeat: Repeat::Once,
            }));
        }
        x += w + 8.0 * u;
    }
    y += chips_h + 6.0 * u;

    let name_w = (inner.width() * 0.34).max(120.0 * u);
    let dur_w = 120.0 * u;
    let add_label = "ADD";
    let rep_label = if state.repeat_forever {
        "REPEAT: ON"
    } else {
        "REPEAT: OFF"
    };
    let add_w = button_width(ui, add_label, u);
    let rep_w = button_width(ui, rep_label, u);

    let name_rect = Rect::from_min_size(Pos2::new(inner.min.x, y), vec2(name_w, form_h));
    let dur_rect =
        Rect::from_min_size(Pos2::new(name_rect.max.x + 8.0 * u, y), vec2(dur_w, form_h));
    let add_rect = Rect::from_min_size(Pos2::new(dur_rect.max.x + 8.0 * u, y), vec2(add_w, form_h));
    let rep_rect = Rect::from_min_size(Pos2::new(add_rect.max.x + 8.0 * u, y), vec2(rep_w, form_h));

    let name_id = Id::unique("timer_form_name");
    let name_resp = ui.put(
        name_rect,
        egui::TextEdit::singleline(&mut state.name)
            .id(name_id)
            .char_limit(MAX_NAME_CHARS)
            .hint_text("NAME (N)")
            .font(mono(13.0 * u))
            .align(egui::Align2::LEFT_CENTER),
    );
    let dur_resp = ui.put(
        dur_rect,
        egui::TextEdit::singleline(&mut state.duration)
            .char_limit(16)
            .hint_text("25:00 · 5m · 1h30m")
            .font(mono(13.0 * u))
            .align(egui::Align2::LEFT_CENTER),
    );
    if state.focus_name {
        name_resp.request_focus();
        state.focus_name = false;
    }
    let enter = ui.input(|i| i.key_pressed(Key::Enter));
    let submit_by_key = enter && (name_resp.lost_focus() || dur_resp.lost_focus());
    let submit_by_button = flat_button(ui, add_rect, "timer_add", add_label, true, c, u);
    if flat_button(ui, rep_rect, "timer_repeat", rep_label, true, c, u) {
        state.repeat_forever = !state.repeat_forever;
    }
    if submit_by_key || submit_by_button {
        submit_form(state, &mut out);
    }

    let (msg, color) = match &state.error {
        Some(e) => (e.as_str(), c.warning),
        None => (
            "TYPE A NAME AND LENGTH (25:00, 5m, 1h30m), THEN ENTER",
            UiColors::fade(c.secondary, 0.7),
        ),
    };
    ui.painter().text(
        Pos2::new(inner.min.x, y + form_h + 4.0 * u),
        Align2::LEFT_TOP,
        msg,
        mono(11.0 * u),
        color,
    );
    out
}

fn submit_form(state: &mut TimersState, out: &mut Vec<UiAction>) {
    match parse_duration(&state.duration) {
        Ok(duration) => {
            out.push(UiAction::Timer(TimerCommand::Add {
                name: state.name.clone(),
                duration,
                repeat: if state.repeat_forever {
                    Repeat::Forever
                } else {
                    Repeat::Once
                },
            }));
            state.name.clear();
            state.duration.clear();
            state.error = None;
        }
        Err(e) => state.error = Some(e.to_string().to_uppercase()),
    }
}

fn draw_list(
    ui: &mut Ui,
    list: Rect,
    state: &mut TimersState,
    v: &TimersView<'_>,
    out: &mut Vec<UiAction>,
) {
    let (c, u) = (v.colors, v.unit);
    if v.timers.is_empty() {
        ui.painter().text(
            list.center(),
            Align2::CENTER_CENTER,
            "NO TIMERS · PRESS 1-5 FOR A PRESET, OR N TO CREATE ONE",
            mono(13.0 * u),
            c.secondary,
        );
        return;
    }
    let row_h = (list.height() / v.timers.len() as f32).clamp(46.0 * u, 66.0 * u);
    let max_rows = ((list.height() / row_h).floor() as usize).max(1);
    let sel = selected_index(state, v.timers).unwrap_or(0);
    let first = (sel + 1).saturating_sub(max_rows);

    for (n, t) in v.timers.iter().enumerate().skip(first).take(max_rows) {
        let row = Rect::from_min_size(
            Pos2::new(list.min.x, list.min.y + (n - first) as f32 * row_h),
            vec2(list.width(), row_h - 4.0 * u),
        );
        draw_row(ui, row, t, state, v, out);
    }
    if v.timers.len() > max_rows {
        ui.painter().text(
            Pos2::new(list.max.x, list.max.y),
            Align2::RIGHT_BOTTOM,
            format!("{} OF {}", sel + 1, v.timers.len()),
            mono(10.0 * u),
            c.secondary,
        );
    }
}

fn draw_row(
    ui: &mut Ui,
    row: Rect,
    t: &TimerView,
    state: &mut TimersState,
    v: &TimersView<'_>,
    out: &mut Vec<UiAction>,
) {
    let (c, u) = (v.colors, v.unit);
    let selected = state.selected == Some(t.id);
    // Registered first so the buttons drawn on top win clicks inside their own rectangles.
    let click = ui.interact(row, Id::unique(("timer_row", t.id.0)), Sense::click());
    if click.clicked() {
        state.selected = Some(t.id);
    }

    let (tint, digits) = match t.status {
        TimerStatus::Running => (c.accent, c.primary),
        TimerStatus::Paused => (c.secondary, c.secondary),
        TimerStatus::Idle => (c.grid, UiColors::fade(c.secondary, 0.8)),
        TimerStatus::Elapsed { .. } => (
            UiColors::mix(c.warning, c.primary, v.pulse * 0.4),
            UiColors::mix(c.warning, c.primary, v.pulse * 0.6),
        ),
    };
    let p = ui.painter();
    p.rect_filled(
        row,
        0.0,
        UiColors::fade(
            if selected { c.accent } else { c.surface },
            if selected { 0.12 } else { 0.4 },
        ),
    );
    p.rect_stroke(
        row,
        0.0,
        Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected { c.accent } else { c.grid },
        ),
        StrokeKind::Inside,
    );
    // Progress bar along the bottom edge.
    let bar = Rect::from_min_size(
        Pos2::new(row.min.x, row.max.y - 3.0 * u),
        vec2(row.width() * t.fraction as f32, 3.0 * u),
    );
    p.rect_filled(bar, 0.0, tint);

    let pad = 12.0 * u;
    p.text(
        Pos2::new(row.min.x + pad, row.min.y + row.height() * 0.34),
        Align2::LEFT_CENTER,
        &t.name,
        bold(14.0 * u),
        c.primary,
    );
    p.text(
        Pos2::new(row.min.x + pad, row.min.y + row.height() * 0.70),
        Align2::LEFT_CENTER,
        status_label(t),
        mono(10.5 * u),
        c.secondary,
    );

    // Buttons on the right, then the digits to their left.
    let btn_h = (row.height() * 0.5).min(28.0 * u);
    let by = row.center().y - btn_h * 0.5 - 1.0 * u;
    let labels = [primary_label(t), "RESET", "X"];
    let mut x = row.max.x - pad;
    let mut rects = Vec::new();
    for l in labels.iter().rev() {
        let w = button_width(ui, l, u).max(if *l == "X" { 30.0 * u } else { 0.0 });
        x -= w;
        rects.push(Rect::from_min_size(Pos2::new(x, by), vec2(w, btn_h)));
        x -= 6.0 * u;
    }
    rects.reverse();
    if flat_button(ui, rects[0], ("tp", t.id.0), labels[0], true, c, u) {
        state.selected = Some(t.id);
        out.push(UiAction::Timer(primary_command(t)));
    }
    let can_reset = !matches!(t.status, TimerStatus::Idle);
    if flat_button(ui, rects[1], ("tr", t.id.0), labels[1], can_reset, c, u) {
        out.push(UiAction::Timer(TimerCommand::Reset(t.id)));
    }
    if flat_button(ui, rects[2], ("tx", t.id.0), labels[2], true, c, u) {
        out.push(UiAction::Timer(TimerCommand::Remove(t.id)));
    }

    let text = fmt::countdown(t.remaining);
    let h = (row.height() * 0.52).min(34.0 * u);
    let w = run_width(&text, h);
    let origin = Pos2::new(x - 14.0 * u - w, row.center().y - h * 0.5 - 2.0 * u);
    if origin.x > row.min.x + 160.0 * u {
        draw_run(
            ui.painter(),
            origin,
            h,
            &text,
            1.0,
            &SegStyle {
                lit: digits,
                glow: tint,
                ghost: UiColors::fade(c.grid, 0.3),
                glow_enabled: matches!(t.status, TimerStatus::Running),
            },
        );
    } else {
        // Too narrow for segment digits: plain monospace text keeps the value readable.
        ui.painter().text(
            Pos2::new(x - 10.0 * u, row.center().y),
            Align2::RIGHT_CENTER,
            text,
            bold(18.0 * u),
            digits,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn view(status: TimerStatus) -> TimerView {
        TimerView {
            id: TimerId(1),
            name: "T".into(),
            duration: Duration::from_secs(60),
            remaining: Duration::from_secs(60),
            fraction: 0.0,
            status,
            repeat: Repeat::Once,
            repeats_done: 0,
        }
    }

    #[test]
    fn primary_command_follows_state() {
        assert_eq!(
            primary_command(&view(TimerStatus::Idle)),
            TimerCommand::Start(TimerId(1))
        );
        assert_eq!(
            primary_command(&view(TimerStatus::Running)),
            TimerCommand::Pause(TimerId(1))
        );
        assert_eq!(
            primary_command(&view(TimerStatus::Paused)),
            TimerCommand::Resume(TimerId(1))
        );
        assert_eq!(
            primary_command(&view(TimerStatus::Elapsed { missed: true })),
            TimerCommand::Acknowledge(TimerId(1))
        );
    }

    #[test]
    fn form_submission_validates_and_clears() {
        let mut s = TimersState {
            name: "Tea".into(),
            duration: "3m".into(),
            ..TimersState::default()
        };
        let mut out = Vec::new();
        submit_form(&mut s, &mut out);
        assert_eq!(
            out,
            vec![UiAction::Timer(TimerCommand::Add {
                name: "Tea".into(),
                duration: Duration::from_secs(180),
                repeat: Repeat::Once
            })]
        );
        assert!(s.name.is_empty() && s.duration.is_empty() && s.error.is_none());

        // Invalid input produces a message and no command, and keeps what the user typed.
        let mut s = TimersState {
            name: "x".into(),
            duration: "banana".into(),
            ..TimersState::default()
        };
        let mut out = Vec::new();
        submit_form(&mut s, &mut out);
        assert!(out.is_empty());
        assert!(s.error.is_some());
        assert_eq!(s.duration, "banana");
    }

    #[test]
    fn selection_recovers_when_the_selected_timer_disappears() {
        let mut s = TimersState {
            selected: Some(TimerId(99)),
            ..TimersState::default()
        };
        normalise_selection(&mut s, &[view(TimerStatus::Idle)]);
        assert_eq!(s.selected, Some(TimerId(1)));
        normalise_selection(&mut s, &[]);
        assert_eq!(s.selected, None);
    }

    #[test]
    fn status_labels_mention_repeats_and_missed() {
        let mut t = view(TimerStatus::Elapsed { missed: true });
        assert_eq!(status_label(&t), "MISSED WHILE AWAY");
        t.status = TimerStatus::Running;
        t.repeat = Repeat::Times(3);
        t.repeats_done = 1;
        assert!(status_label(&t).ends_with("REPEAT 1/3"));
        t.repeat = Repeat::Forever;
        assert!(status_label(&t).contains('∞'));
    }
}
