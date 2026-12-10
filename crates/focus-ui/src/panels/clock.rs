//! The hero panel: large seven-segment time, date line, and the day-progression instrument.

use egui::text::{LayoutJob, TextFormat};
use egui::{Align, Align2, Painter, Pos2, Rect, Stroke, vec2};
use focus_ascii::progress_bar;
use focus_config::ClockConfig;
use focus_core::{ClockSnapshot, TimeFormat};

use crate::fmt::{day_length, hms, percent};
use crate::style::{UiColors, bold, mono};
use crate::widgets::ascii_view::cell_size;
use crate::widgets::segments::{SegStyle, draw_run, run_width};

/// Fraction of the second-digits height relative to the hours/minutes.
const SECONDS_SCALE: f32 = 0.5;
/// Fraction of the millisecond-digits height relative to the hours/minutes.
const MILLIS_SCALE: f32 = 0.28;

/// Inputs for [`draw`].
#[derive(Debug)]
pub struct ClockView<'a> {
    /// Current snapshot.
    pub clock: &'a ClockSnapshot,
    /// Clock presentation settings.
    pub config: &'a ClockConfig,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
    /// Whether animation is running (enables the colon pulse and glow).
    pub animating: bool,
}

/// Which pieces of the time are shown, as display strings.
struct TimeRuns {
    main: String,
    seconds: Option<String>,
    millis: Option<String>,
    meridiem: Option<&'static str>,
}

fn time_runs(clock: &ClockSnapshot, cfg: &ClockConfig) -> TimeRuns {
    let parts = clock.time_parts(TimeFormat {
        hour12: matches!(cfg.hour_format, focus_config::HourFormat::H12),
        seconds: cfg.show_seconds,
        millis: cfg.show_millis && cfg.show_seconds,
    });
    TimeRuns {
        main: format!("{}:{}", parts.hours, parts.minutes),
        seconds: parts.seconds,
        millis: parts.millis,
        meridiem: parts.meridiem,
    }
}

/// Total width of all runs per unit of digit height (width is linear in `h`).
fn width_per_height(runs: &TimeRuns) -> f32 {
    let gap = 0.28;
    let mut w = run_width(&runs.main, 1.0);
    if let Some(s) = &runs.seconds {
        w += gap + run_width(s, SECONDS_SCALE);
    }
    if let Some(ms) = &runs.millis {
        w += gap * 0.6 + run_width(ms, MILLIS_SCALE);
    }
    w
}

/// Paints the clock panel into `rect`.
pub fn draw(painter: &Painter, rect: Rect, v: &ClockView<'_>) {
    let u = v.unit;
    let c = v.colors;
    let runs = time_runs(v.clock, v.config);

    // Vertical budget (points).
    let date_h = 34.0 * u;
    let progress_h = 128.0 * u;
    let gaps = 22.0 * u + 30.0 * u;
    let avail_h = (rect.height() - date_h - progress_h - gaps).max(60.0 * u);
    let k = width_per_height(&runs).max(0.01);
    let digit_h = avail_h
        .min(rect.width() * 0.96 / k)
        .min(rect.height() * 0.55)
        .max(40.0 * u);

    let total_h = date_h + 22.0 * u + digit_h + 30.0 * u + progress_h;
    let top = rect.min.y + ((rect.height() - total_h) * 0.5).max(0.0);

    draw_date(
        painter,
        Rect::from_min_size(Pos2::new(rect.min.x, top), vec2(rect.width(), date_h)),
        v,
    );

    // --- Numerals ---
    let digits_top = top + date_h + 22.0 * u;
    let style = SegStyle {
        lit: c.primary,
        glow: c.accent,
        ghost: UiColors::fade(c.grid, 0.38),
        glow_enabled: true,
    };
    let colon_brightness = if v.animating {
        1.0 - 0.55 * v.clock.second_fraction().powf(1.6)
    } else {
        1.0
    };
    let total_w = width_per_height(&runs) * digit_h;
    let mut x = rect.center().x - total_w * 0.5;
    let bottom = digits_top + digit_h;

    let main_w = draw_run(
        painter,
        Pos2::new(x, digits_top),
        digit_h,
        &runs.main,
        colon_brightness,
        &style,
    );
    x += main_w + 0.28 * digit_h;

    if let Some(sec) = &runs.seconds {
        let h = digit_h * SECONDS_SCALE;
        let sec_w = draw_run(
            painter,
            Pos2::new(x, bottom - h),
            h,
            sec,
            1.0,
            &SegStyle {
                lit: c.accent,
                glow: c.accent,
                ..style
            },
        );
        if let Some(m) = runs.meridiem {
            painter.text(
                Pos2::new(x, digits_top),
                Align2::LEFT_TOP,
                m,
                bold(digit_h * 0.14),
                c.secondary,
            );
        }
        x += sec_w + 0.28 * 0.6 * digit_h;
        if let Some(ms) = &runs.millis {
            let hm = digit_h * MILLIS_SCALE;
            draw_run(
                painter,
                Pos2::new(x, bottom - hm),
                hm,
                ms,
                1.0,
                &SegStyle {
                    lit: c.secondary,
                    glow_enabled: false,
                    ..style
                },
            );
        }
    } else if let Some(m) = runs.meridiem {
        // No seconds: put AM/PM at the top-right of the digits.
        painter.text(
            Pos2::new(x - 0.1 * digit_h, digits_top),
            Align2::LEFT_TOP,
            m,
            bold(digit_h * 0.14),
            c.secondary,
        );
    }

    // --- Day progression ---
    let progress_top = bottom + 30.0 * u;
    draw_day_progress(
        painter,
        Rect::from_min_size(
            Pos2::new(rect.min.x, progress_top),
            vec2(rect.width(), progress_h),
        ),
        v,
    );
}

fn draw_date(painter: &Painter, rect: Rect, v: &ClockView<'_>) {
    let d = v.clock.date_parts();
    let text = format!("{}  ·  {} {} {}", d.weekday, d.day, d.month, d.year);
    let mut job = LayoutJob::default();
    job.wrap.max_width = f32::INFINITY;
    job.append(
        &text,
        0.0,
        TextFormat {
            font_id: bold(22.0 * v.unit),
            color: v.colors.accent,
            extra_letter_spacing: 3.0 * v.unit,
            valign: Align::TOP,
            ..Default::default()
        },
    );
    let galley = painter.layout_job(job);
    let pos = Pos2::new(rect.center().x - galley.size().x * 0.5, rect.min.y);
    painter.galley(pos, galley, v.colors.accent);
}

fn draw_day_progress(painter: &Painter, rect: Rect, v: &ClockView<'_>) {
    let (u, c) = (v.unit, v.colors);
    let day = &v.clock.day;

    // Bar metrics: as many monospace cells as fit in ~86 % of the width.
    let font = mono(18.0 * u);
    let cell = cell_size(painter, &font);
    let max_w = (rect.width() * 0.86).min(1500.0 * u);
    let chars = ((max_w / cell.x).floor() as usize).max(8);
    let bar_w = chars as f32 * cell.x;
    let left = rect.center().x - bar_w * 0.5;

    // Header row: label left, percentage right.
    let y0 = rect.min.y;
    painter.text(
        Pos2::new(left, y0),
        Align2::LEFT_TOP,
        "DAY PROGRESSION",
        bold(12.0 * u),
        c.secondary,
    );
    painter.text(
        Pos2::new(left + bar_w, y0 - 2.0 * u),
        Align2::RIGHT_TOP,
        percent(day.fraction),
        bold(18.0 * u),
        c.primary,
    );

    // The bar itself.
    let bar = progress_bar(day.fraction, chars);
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
    let by = y0 + 26.0 * u;
    painter.galley(Pos2::new(left, by), painter.layout_job(job), c.accent);

    // Ticks every 6 hours of the day (positions are fractions of the real day length).
    let ty = by + cell.y + 3.0 * u;
    for (i, label) in ["00", "06", "12", "18", "24"].into_iter().enumerate() {
        let x = left + bar_w * (i as f32 / 4.0);
        painter.line_segment(
            [Pos2::new(x, ty), Pos2::new(x, ty + 5.0 * u)],
            Stroke::new(1.0, c.secondary),
        );
        painter.text(
            Pos2::new(x, ty + 7.0 * u),
            Align2::CENTER_TOP,
            label,
            mono(11.0 * u),
            c.secondary,
        );
    }

    // Stats row.
    let sy = ty + 28.0 * u;
    let small = mono(12.0 * u);
    painter.text(
        Pos2::new(left, sy),
        Align2::LEFT_TOP,
        format!("ELAPSED {}", hms(day.elapsed)),
        small.clone(),
        c.secondary,
    );
    let is_odd_day = day.length.as_secs() != 24 * 3600;
    painter.text(
        Pos2::new(left + bar_w * 0.5, sy),
        Align2::CENTER_TOP,
        format!("DAY LENGTH {}", day_length(day.length)),
        small.clone(),
        if is_odd_day { c.warning } else { c.secondary },
    );
    painter.text(
        Pos2::new(left + bar_w, sy),
        Align2::RIGHT_TOP,
        format!("REMAINING {}", hms(day.remaining)),
        small,
        c.secondary,
    );
}
