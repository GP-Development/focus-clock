//! The SKY page (M7, ADR-0012): sun altitude curve for the local day, today's sun events, and the moon.
//!
//! Everything shown is computed by `focus-core::sky` from a location the user typed into `config.toml`; this panel
//! only paints a [`SkyReport`].

use egui::{Align2, Color32, Pos2, Rect, Stroke, Ui, vec2};
use focus_core::{PolarState, SkyReport, SkyState, TimeParts};

use crate::style::{UiColors, bold, mono};
use crate::widgets::ascii_view::{cell_size, paint_grid};
use crate::widgets::frame::draw_panel;

/// Read-only inputs.
#[derive(Debug)]
pub struct SkyView<'a> {
    /// The computed report; `None` when no location is configured.
    pub report: Option<&'a SkyReport>,
    /// Whether `[location]` is enabled in the config (distinguishes "not set up" from "could not compute").
    pub location_enabled: bool,
    /// Colours.
    pub colors: &'a UiColors,
    /// UI scale.
    pub unit: f32,
}

/// `N`, `NNE`, … for an azimuth in degrees (any finite value; non-finite reads as `N`).
#[must_use]
pub fn compass(azimuth_deg: f64) -> &'static str {
    const POINTS: [&str; 16] = [
        "N", "NNE", "NE", "ENE", "E", "ESE", "SE", "SSE", "S", "SSW", "SW", "WSW", "W", "WNW",
        "NW", "NNW",
    ];
    if !azimuth_deg.is_finite() {
        return POINTS[0];
    }
    let i = ((azimuth_deg.rem_euclid(360.0) / 22.5).round() as usize) % 16;
    POINTS[i]
}

/// `51.51°N 0.13°W` for a coordinate pair.
#[must_use]
pub fn format_coords(lat: f64, lon: f64) -> String {
    format!(
        "{:.2}°{} {:.2}°{}",
        lat.abs(),
        if lat < 0.0 { 'S' } else { 'N' },
        lon.abs(),
        if lon < 0.0 { 'W' } else { 'E' }
    )
}

/// `3H 12M`, `45M` or `<1M` for a duration in seconds.
#[must_use]
pub fn format_in(seconds: u64) -> String {
    let m = seconds / 60;
    match (m / 60, m % 60) {
        (0, 0) => "<1M".to_owned(),
        (0, m) => format!("{m}M"),
        (h, m) => format!("{h}H {m:02}M"),
    }
}

fn hm(t: &Option<TimeParts>) -> String {
    t.as_ref().map_or_else(
        || "—".to_owned(),
        |t| {
            format!(
                "{}:{}{}",
                t.hours,
                t.minutes,
                t.meridiem.map_or(String::new(), |m| format!(" {m}"))
            )
        },
    )
}

fn state_color(s: SkyState, c: &UiColors) -> Color32 {
    match s {
        SkyState::Day => c.accent,
        SkyState::Civil | SkyState::Nautical => c.primary,
        SkyState::Astronomical | SkyState::Night => c.secondary,
    }
}

/// Paints the page.
pub fn draw(ui: &Ui, rect: Rect, v: &SkyView<'_>) {
    let (c, u) = (v.colors, v.unit);
    let inner = draw_panel(ui.painter(), rect, "SKY", c, u);
    let p = ui.painter();
    let Some(r) = v.report else {
        let (line1, line2) = if v.location_enabled {
            (
                "SKY DATA UNAVAILABLE",
                "THE TIME IS OUT OF THE SUPPORTED RANGE",
            )
        } else {
            (
                "NO LOCATION SET",
                "ADD  [location]  enabled = true · latitude · longitude  TO config.toml",
            )
        };
        p.text(
            inner.center() - vec2(0.0, 12.0 * u),
            Align2::CENTER_CENTER,
            line1,
            bold(16.0 * u),
            c.primary,
        );
        p.text(
            inner.center() + vec2(0.0, 10.0 * u),
            Align2::CENTER_CENTER,
            line2,
            mono(11.0 * u),
            c.secondary,
        );
        p.text(
            inner.center() + vec2(0.0, 30.0 * u),
            Align2::CENTER_CENTER,
            "MANUAL ENTRY ONLY · THE LOCATION IS NEVER LOOKED UP OR SENT ANYWHERE",
            mono(10.0 * u),
            c.secondary,
        );
        return;
    };

    let place = if r.name.is_empty() {
        format_coords(r.latitude, r.longitude)
    } else {
        format!(
            "{} · {}",
            r.name.to_uppercase(),
            format_coords(r.latitude, r.longitude)
        )
    };
    p.text(
        Pos2::new(inner.max.x, rect.min.y + 15.0 * u),
        Align2::RIGHT_CENTER,
        place,
        mono(10.5 * u),
        c.secondary,
    );

    // Chart on top; facts bottom-left; the moon bottom-right when there is room for it.
    let chart_h = (inner.height() * 0.46).max(80.0 * u);
    let chart = Rect::from_min_size(inner.min, vec2(inner.width() - 6.0 * u, chart_h));
    draw_curve(ui, chart, r, v);
    let lower = Rect::from_min_max(Pos2::new(inner.min.x, chart.max.y + 10.0 * u), inner.max);
    let show_moon = lower.width() >= 520.0 * u && lower.height() >= 130.0 * u;
    let moon_w = if show_moon { lower.width() * 0.28 } else { 0.0 };
    draw_facts(
        ui,
        Rect::from_min_max(
            lower.min,
            Pos2::new(lower.max.x - moon_w - 12.0 * u, lower.max.y),
        ),
        r,
        v,
    );
    if show_moon {
        draw_moon(
            ui,
            Rect::from_min_max(Pos2::new(lower.max.x - moon_w, lower.min.y), lower.max),
            r,
            v,
        );
    }
}

fn draw_curve(ui: &Ui, area: Rect, r: &SkyReport, v: &SkyView<'_>) {
    let (c, u) = (v.colors, v.unit);
    let p = ui.painter();
    let plot = Rect::from_min_max(
        Pos2::new(area.min.x + 34.0 * u, area.min.y + 6.0 * u),
        Pos2::new(area.max.x - 6.0 * u, area.max.y - 18.0 * u),
    );
    if plot.width() < 20.0 || plot.height() < 20.0 || r.curve.len() < 2 {
        return;
    }
    let (mut lo, mut hi) = (
        r.curve.iter().copied().fold(f32::MAX, f32::min),
        r.curve.iter().copied().fold(f32::MIN, f32::max),
    );
    lo = lo.clamp(-90.0, -10.0);
    hi = hi.clamp(10.0, 90.0);
    let y_of = |alt: f32| plot.max.y - (alt.clamp(lo, hi) - lo) / (hi - lo) * plot.height();
    let x_of = |f: f32| plot.min.x + f.clamp(0.0, 1.0) * plot.width();

    // Night band (below the horizon) and the horizon line.
    let horizon = y_of(0.0);
    p.rect_filled(
        Rect::from_min_max(Pos2::new(plot.min.x, horizon), plot.max),
        0.0,
        UiColors::fade(c.grid, 0.35),
    );
    p.rect_stroke(
        plot,
        0.0,
        Stroke::new(1.0, c.grid),
        egui::StrokeKind::Inside,
    );
    p.line_segment(
        [
            Pos2::new(plot.min.x, horizon),
            Pos2::new(plot.max.x, horizon),
        ],
        Stroke::new(1.0, c.secondary),
    );
    // Hour grid every 6 h of the local day (labels are fractions of the real day length).
    for (i, label) in ["00", "06", "12", "18", "24"].iter().enumerate() {
        let x = x_of(i as f32 / 4.0);
        p.line_segment(
            [Pos2::new(x, plot.min.y), Pos2::new(x, plot.max.y)],
            Stroke::new(1.0, UiColors::fade(c.grid, 0.6)),
        );
        let align = match i {
            0 => Align2::LEFT_TOP,
            4 => Align2::RIGHT_TOP,
            _ => Align2::CENTER_TOP,
        };
        p.text(
            Pos2::new(x, plot.max.y + 3.0 * u),
            align,
            *label,
            mono(9.5 * u),
            c.secondary,
        );
    }
    for alt in [0.0_f32, hi.round()] {
        p.text(
            Pos2::new(plot.min.x - 4.0 * u, y_of(alt)),
            Align2::RIGHT_CENTER,
            format!("{alt:.0}°"),
            mono(9.5 * u),
            c.secondary,
        );
    }

    // The curve: bright above the horizon, dim below.
    let n = r.curve.len();
    for (i, w) in r.curve.windows(2).enumerate() {
        let (f0, f1) = (i as f32 / (n - 1) as f32, (i + 1) as f32 / (n - 1) as f32);
        let color = if (w[0] + w[1]) * 0.5 > -0.833 {
            c.accent
        } else {
            c.secondary
        };
        p.line_segment(
            [
                Pos2::new(x_of(f0), y_of(w[0])),
                Pos2::new(x_of(f1), y_of(w[1])),
            ],
            Stroke::new(2.0 * u.max(0.75), color),
        );
    }
    // Sunrise / sunset ticks.
    for f in [r.rise_fraction, r.set_fraction].into_iter().flatten() {
        let x = x_of(f);
        p.line_segment(
            [
                Pos2::new(x, horizon - 5.0 * u),
                Pos2::new(x, horizon + 5.0 * u),
            ],
            Stroke::new(2.0, c.primary),
        );
    }
    // "Now" marker.
    let now_x = x_of(r.day_fraction);
    p.line_segment(
        [Pos2::new(now_x, plot.min.y), Pos2::new(now_x, plot.max.y)],
        Stroke::new(1.0, UiColors::fade(c.primary, 0.7)),
    );
    p.circle_filled(
        Pos2::new(now_x, y_of(r.sun.altitude_deg as f32)),
        4.5 * u,
        c.primary,
    );
}

fn draw_facts(ui: &Ui, area: Rect, r: &SkyReport, v: &SkyView<'_>) {
    let (c, u) = (v.colors, v.unit);
    let p = ui.painter();
    let alt = r.sun.altitude_deg;
    let polar = match r.polar {
        PolarState::Normal => "",
        PolarState::MidnightSun => " · MIDNIGHT SUN",
        PolarState::PolarNight => " · POLAR NIGHT",
    };
    p.text(
        area.min,
        Align2::LEFT_TOP,
        format!("{}{}", r.state.label(), polar),
        bold(16.0 * u),
        state_color(r.state, c),
    );
    if let Some(n) = &r.next {
        p.text(
            Pos2::new(area.max.x, area.min.y + 2.0 * u),
            Align2::RIGHT_TOP,
            format!("{} IN {}", n.label, format_in(n.in_seconds)),
            bold(13.0 * u),
            c.primary,
        );
    }
    let moon = &r.moon;
    let rows: [(&str, String); 10] = [
        ("SUN ALTITUDE", format!("{alt:+.1}°")),
        (
            "SUN AZIMUTH",
            format!("{:.0}° {}", r.sun.azimuth_deg, compass(r.sun.azimuth_deg)),
        ),
        ("SUNRISE", hm(&r.sunrise)),
        ("SUNSET", hm(&r.sunset)),
        ("SOLAR NOON", hm(&Some(r.solar_noon.clone()))),
        ("DAY LENGTH", r.day_length.clone()),
        ("CIVIL DAWN", hm(&r.civil_dawn)),
        ("CIVIL DUSK", hm(&r.civil_dusk)),
        ("MAX ALTITUDE", format!("{:+.1}°", r.max_altitude_deg)),
        (
            "MOON",
            format!(
                "{} · {:.0}%",
                moon.name().label(),
                moon.illumination * 100.0
            ),
        ),
    ];
    let top = area.min.y + 30.0 * u;
    let cols = if area.width() >= 560.0 * u { 2 } else { 1 };
    let per_col = rows.len().div_ceil(cols);
    let col_w = area.width() / cols as f32;
    let row_h = ((area.max.y - top) / per_col as f32).clamp(14.0 * u, 26.0 * u);
    for (i, (label, value)) in rows.iter().enumerate() {
        let (col, row) = (i / per_col, i % per_col);
        let x = area.min.x + col as f32 * col_w;
        let y = top + row as f32 * row_h;
        if y + row_h > area.max.y + 1.0 {
            break;
        }
        p.text(
            Pos2::new(x, y),
            Align2::LEFT_TOP,
            *label,
            mono(10.5 * u),
            c.secondary,
        );
        p.text(
            Pos2::new(x + col_w - 18.0 * u, y),
            Align2::RIGHT_TOP,
            value,
            bold(12.0 * u),
            c.primary,
        );
    }
}

fn draw_moon(ui: &Ui, area: Rect, r: &SkyReport, v: &SkyView<'_>) {
    let (c, u) = (v.colors, v.unit);
    let p = ui.painter();
    let font = mono(10.0 * u);
    let cell = cell_size(p, &font);
    if cell.x <= 0.0 || cell.y <= 0.0 {
        return;
    }
    let text_h = 44.0 * u;
    let rows = (((area.height() - text_h) / cell.y).floor() as usize).clamp(4, 14);
    let cols = ((rows as f32 * cell.y / cell.x).round() as usize).clamp(4, 60);
    let grid = focus_ascii::moon_disc(cols, rows, r.moon.cycle);
    let size = vec2(grid.width() as f32 * cell.x, grid.height() as f32 * cell.y);
    let origin = Pos2::new(area.center().x - size.x * 0.5, area.min.y + 6.0 * u);
    paint_grid(
        p,
        origin,
        &grid,
        &font,
        cell,
        UiColors::fade(c.secondary, 0.8),
        c.primary,
    );
    let y = origin.y + size.y + 12.0 * u;
    let m = &r.moon;
    p.text(
        Pos2::new(area.center().x, y),
        Align2::CENTER_TOP,
        m.name().label(),
        bold(12.0 * u),
        c.accent,
    );
    p.text(
        Pos2::new(area.center().x, y + 18.0 * u),
        Align2::CENTER_TOP,
        format!(
            "{:.0}% LIT · AGE {:.1} D",
            m.illumination * 100.0,
            m.age_days
        ),
        mono(10.5 * u),
        c.secondary,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compass_points() {
        assert_eq!(compass(0.0), "N");
        assert_eq!(compass(90.0), "E");
        assert_eq!(compass(180.0), "S");
        assert_eq!(compass(270.0), "W");
        assert_eq!(compass(359.9), "N");
        assert_eq!(compass(-90.0), "W");
        assert_eq!(compass(f64::NAN), "N");
        assert_eq!(compass(1.0e9), compass(1.0e9 % 360.0));
    }

    #[test]
    fn coordinates_are_signed_into_hemispheres() {
        assert_eq!(format_coords(51.5074, -0.1278), "51.51°N 0.13°W");
        assert_eq!(format_coords(-33.87, 151.21), "33.87°S 151.21°E");
    }

    #[test]
    fn countdown_text() {
        assert_eq!(format_in(20), "<1M");
        assert_eq!(format_in(45 * 60), "45M");
        assert_eq!(format_in(3 * 3600 + 5 * 60), "3H 05M");
    }
}
