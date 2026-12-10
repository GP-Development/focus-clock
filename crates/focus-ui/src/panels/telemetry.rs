//! Left column: clock/zone telemetry and renderer information.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Align2, Painter, Pos2, Rect, Stroke};
use focus_ascii::progress_bar;
use focus_config::PerformanceProfile;
use focus_core::ClockSnapshot;

use crate::actions::RenderInfo;
use crate::fmt::{day_length, days_hours, percent};
use crate::style::{UiColors, bold, mono};
use crate::widgets::ascii_view::cell_size;
use crate::widgets::frame::draw_panel;

/// Inputs for [`draw`].
#[derive(Debug)]
pub struct TelemetryView<'a> {
    /// Current snapshot.
    pub clock: &'a ClockSnapshot,
    /// Renderer diagnostics.
    pub render: &'a RenderInfo,
    /// Active performance profile.
    pub profile: PerformanceProfile,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

struct Rows<'p> {
    painter: &'p Painter,
    x0: f32,
    x1: f32,
    y: f32,
    step: f32,
    colors: UiColors,
    unit: f32,
}

impl Rows<'_> {
    fn row(&mut self, label: &str, value: &str, value_color: egui::Color32) {
        self.painter.text(
            Pos2::new(self.x0, self.y),
            Align2::LEFT_TOP,
            label,
            mono(11.0 * self.unit),
            self.colors.secondary,
        );
        self.painter.text(
            Pos2::new(self.x1, self.y),
            Align2::RIGHT_TOP,
            value,
            bold(13.0 * self.unit),
            value_color,
        );
        self.y += self.step;
    }

    fn gap(&mut self, extra: f32) {
        self.y += extra * self.unit;
    }

    fn rule(&mut self) {
        let y = self.y + 2.0 * self.unit;
        self.painter.line_segment(
            [Pos2::new(self.x0, y), Pos2::new(self.x1, y)],
            Stroke::new(1.0, UiColors::fade(self.colors.grid, 0.9)),
        );
        self.y += 10.0 * self.unit;
    }
}

/// Paints the telemetry panel into `rect`.
pub fn draw(painter: &Painter, rect: Rect, v: &TelemetryView<'_>) {
    let (c, u, clock) = (v.colors, v.unit, v.clock);
    let inner = draw_panel(painter, rect, "TELEMETRY", c, u);
    let mut rows = Rows {
        painter,
        x0: inner.min.x,
        x1: inner.max.x,
        y: inner.min.y,
        step: 22.0 * u,
        colors: *c,
        unit: u,
    };

    let utc = clock.utc_time_parts();
    let utc_text = format!(
        "{}:{}:{}",
        utc.hours,
        utc.minutes,
        utc.seconds.unwrap_or_default()
    );
    rows.row("ZONE", &clock.zone_label, c.primary);
    rows.row("OFFSET", &clock.offset_label, c.primary);
    rows.row(
        "DST",
        if clock.is_dst { "ACTIVE" } else { "INACTIVE" },
        if clock.is_dst { c.warning } else { c.secondary },
    );
    rows.row("UTC", &utc_text, c.accent);
    rows.rule();
    rows.row("ISO WEEK", &format!("W{:02}", clock.iso_week), c.primary);
    rows.row(
        "DAY OF YEAR",
        &format!("{} / {}", clock.day_of_year, clock.days_in_year),
        c.primary,
    );
    rows.row(
        "DAY LENGTH",
        &day_length(clock.day.length),
        if clock.day.length.as_secs() == 24 * 3600 {
            c.primary
        } else {
            c.warning
        },
    );
    rows.gap(4.0);

    // Year progression bar.
    let font = mono(13.0 * u);
    let cell = cell_size(painter, &font);
    let chars = (((rows.x1 - rows.x0) / cell.x).floor() as usize).max(4);
    painter.text(
        Pos2::new(rows.x0, rows.y),
        Align2::LEFT_TOP,
        "YEAR",
        mono(11.0 * u),
        c.secondary,
    );
    painter.text(
        Pos2::new(rows.x1, rows.y),
        Align2::RIGHT_TOP,
        percent(clock.year.fraction),
        bold(13.0 * u),
        c.primary,
    );
    rows.y += 20.0 * u;
    let bar = progress_bar(clock.year.fraction, chars);
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    for (text, color) in [
        (&bar.filled, c.accent),
        (&bar.track, UiColors::fade(c.grid, 0.9)),
    ] {
        if !text.is_empty() {
            job.append(
                text,
                0.0,
                TextFormat {
                    font_id: font.clone(),
                    color,
                    valign: Align::TOP,
                    ..Default::default()
                },
            );
        }
    }
    painter.galley(
        Pos2::new(rows.x0, rows.y),
        painter.layout_job(job),
        c.accent,
    );
    rows.y += cell.y + 2.0 * u;
    painter.text(
        Pos2::new(rows.x1, rows.y),
        Align2::RIGHT_TOP,
        format!("{} LEFT", days_hours(clock.year.remaining)),
        mono(11.0 * u),
        c.secondary,
    );
    rows.y += 26.0 * u;

    rows.rule();
    rows.row("GPU", &truncate(&v.render.adapter, 22), c.primary);
    rows.row("BACKEND", &v.render.backend.to_uppercase(), c.primary);
    rows.row("PROFILE", v.profile.label(), c.accent);
}

fn truncate(s: &str, max_chars: usize) -> String {
    if s.chars().count() <= max_chars {
        s.to_owned()
    } else {
        let mut t: String = s.chars().take(max_chars.saturating_sub(1)).collect();
        t.push('…');
        t
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncation_is_char_safe() {
        assert_eq!(truncate("short", 22), "short");
        assert_eq!(
            truncate("NVIDIA GeForce RTX 4070 Laptop GPU", 22)
                .chars()
                .count(),
            22
        );
        assert_eq!(truncate("ααααααα", 4), "ααα…");
    }
}
