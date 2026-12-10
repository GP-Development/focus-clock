//! The world-clock page: one row per configured zone with local time, offset, difference from home and a 24-hour
//! day/night strip.

use egui::{Align2, Pos2, Rect, Stroke, StrokeKind, Ui, vec2};
use focus_core::world::{DAY_END_HOUR, DAY_START_HOUR};
use focus_core::{WorldRow, format_delta};

use crate::style::{UiColors, bold, mono};
use crate::widgets::frame::draw_panel;

/// Read-only inputs.
#[derive(Debug)]
pub struct WorldView<'a> {
    /// Rows from [`focus_core::WorldClock::rows`].
    pub rows: &'a [WorldRow],
    /// Home zone label (what the main clock shows), e.g. `Europe/London`.
    pub home_label: &'a str,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
    /// Whether to show seconds in the times.
    pub seconds: bool,
}

/// `TODAY`, `TOMORROW`, `YESTERDAY`, or `+2D` / `-2D`.
#[must_use]
pub fn day_tag(shift: i8) -> String {
    match shift {
        0 => "TODAY".to_owned(),
        1 => "TOMORROW".to_owned(),
        -1 => "YESTERDAY".to_owned(),
        n if n > 0 => format!("+{n}D"),
        n => format!("{n}D"),
    }
}

fn time_text(row: &WorldRow, seconds: bool) -> String {
    let t = &row.time;
    let mut s = format!("{}:{}", t.hours, t.minutes);
    if seconds && let Some(sec) = &t.seconds {
        s.push(':');
        s.push_str(sec);
    }
    if let Some(m) = t.meridiem {
        s.push(' ');
        s.push_str(m);
    }
    s
}

/// Paints the page.
pub fn draw(ui: &Ui, rect: Rect, v: &WorldView<'_>) {
    let (c, u) = (v.colors, v.unit);
    let inner = draw_panel(ui.painter(), rect, "WORLD CLOCK", c, u);
    let p = ui.painter();
    p.text(
        Pos2::new(inner.max.x, rect.min.y + 15.0 * u),
        Align2::RIGHT_CENTER,
        format!("DIFFERENCES FROM {}", v.home_label.to_uppercase()),
        mono(10.5 * u),
        c.secondary,
    );
    if v.rows.is_empty() {
        p.text(
            inner.center(),
            Align2::CENTER_CENTER,
            "NO ZONES · ADD [[world.zones]] ENTRIES TO config.toml",
            mono(13.0 * u),
            c.secondary,
        );
        return;
    }
    let row_h = (inner.height() / v.rows.len() as f32).clamp(34.0 * u, 62.0 * u);
    let max_rows = ((inner.height() / row_h).floor() as usize).max(1);
    let compact = inner.width() < 640.0 * u;

    for (i, row) in v.rows.iter().take(max_rows).enumerate() {
        let r = Rect::from_min_size(
            Pos2::new(inner.min.x, inner.min.y + i as f32 * row_h),
            vec2(inner.width(), row_h - 4.0 * u),
        );
        draw_row(p, r, row, v, compact);
    }
    if v.rows.len() > max_rows {
        p.text(
            inner.right_bottom(),
            Align2::RIGHT_BOTTOM,
            format!("+{} MORE (WINDOW TOO SMALL)", v.rows.len() - max_rows),
            mono(10.0 * u),
            c.warning,
        );
    }
}

fn draw_row(p: &egui::Painter, r: Rect, row: &WorldRow, v: &WorldView<'_>, compact: bool) {
    let (c, u) = (v.colors, v.unit);
    p.rect_filled(r, 0.0, UiColors::fade(c.surface, 0.4));
    p.rect_stroke(r, 0.0, Stroke::new(1.0, c.grid), StrokeKind::Inside);
    let pad = 12.0 * u;
    let mid = r.center().y;

    // Day / night marker.
    let (glyph, gcolor) = if row.is_day {
        ("● DAY", c.accent)
    } else {
        ("○ NIGHT", c.secondary)
    };
    p.text(
        Pos2::new(r.min.x + pad, r.min.y + r.height() * 0.30),
        Align2::LEFT_CENTER,
        &row.label,
        bold(14.0 * u),
        c.primary,
    );
    p.text(
        Pos2::new(r.min.x + pad, r.min.y + r.height() * 0.72),
        Align2::LEFT_CENTER,
        format!("{} · {}", glyph, row.zone_name),
        mono(10.0 * u),
        gcolor,
    );

    // Right side: time, then difference and date, laid out from the right edge.
    let time = time_text(row, v.seconds);
    p.text(
        Pos2::new(r.max.x - pad, mid),
        Align2::RIGHT_CENTER,
        &time,
        bold(22.0 * u),
        if row.is_day { c.primary } else { c.secondary },
    );
    if compact {
        return;
    }
    let time_w = p.layout_no_wrap(time, bold(22.0 * u), c.primary).size().x;
    let x = r.max.x - pad - time_w - 22.0 * u;
    let delta = if row.delta_seconds == 0 {
        "SAME AS HOME".to_owned()
    } else {
        format!("{} FROM HOME", format_delta(row.delta_seconds))
    };
    p.text(
        Pos2::new(x, r.min.y + r.height() * 0.30),
        Align2::RIGHT_CENTER,
        delta,
        bold(12.0 * u),
        c.accent,
    );
    p.text(
        Pos2::new(x, r.min.y + r.height() * 0.72),
        Align2::RIGHT_CENTER,
        format!(
            "{} {} {} · {}{}",
            &row.date.weekday[..3.min(row.date.weekday.len())],
            row.date.day,
            &row.date.month[..3.min(row.date.month.len())],
            day_tag(row.day_shift),
            if row.is_dst { " · DST" } else { "" }
        ),
        mono(10.0 * u),
        c.secondary,
    );

    // 24-hour strip in the middle: daytime hours lit, current hour marked.
    let strip_w = (r.width() * 0.22).clamp(80.0 * u, 220.0 * u);
    let sx = r.min.x + r.width() * 0.34;
    let cell = strip_w / 24.0;
    let sy = mid - 5.0 * u;
    let hour = row.time.hours.parse::<i8>().unwrap_or(0);
    // 12-hour display means the parsed hour is not the 24-hour value; derive from meridiem.
    let hour24 = match row.time.meridiem {
        Some("PM") => (hour % 12) + 12,
        Some(_) => hour % 12,
        None => hour,
    };
    for h in 0..24_i8 {
        let day = (DAY_START_HOUR..DAY_END_HOUR).contains(&h);
        let cell_rect = Rect::from_min_size(
            Pos2::new(sx + f32::from(h) * cell, sy),
            vec2(cell - 1.0, 10.0 * u),
        );
        let base = if day {
            UiColors::fade(c.accent, 0.55)
        } else {
            UiColors::fade(c.grid, 0.8)
        };
        p.rect_filled(cell_rect, 0.0, base);
        if h == hour24 {
            p.rect_stroke(
                cell_rect.expand(1.5),
                0.0,
                Stroke::new(1.5, c.primary),
                StrokeKind::Outside,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn day_tags() {
        assert_eq!(day_tag(0), "TODAY");
        assert_eq!(day_tag(1), "TOMORROW");
        assert_eq!(day_tag(-1), "YESTERDAY");
        assert_eq!(day_tag(2), "+2D");
        assert_eq!(day_tag(-2), "-2D");
    }
}
