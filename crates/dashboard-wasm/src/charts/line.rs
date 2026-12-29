//! Weekly trend line chart with a 7-point rolling average.

use crate::canvas::Canvas;
use crate::charts::{draw_grid, fmt_time, short_date, Theme};

const BLUE: &str = "#3b82f6";
const AMBER: &str = "#f59e0b";
const MARGIN_LEFT: f64 = 52.0;
const MARGIN_RIGHT: f64 = 16.0;
const MARGIN_TOP: f64 = 26.0;
const MARGIN_BOTTOM: f64 = 34.0;

/// Tooltip for the week point nearest `(x, y)`.
pub fn hit_test(w: f64, h: f64, weeks: &[(String, f64)], x: f64, y: f64) -> Option<String> {
    if weeks.is_empty() {
        return None;
    }
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    let plot_h = (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);
    if x < MARGIN_LEFT || x > MARGIN_LEFT + plot_w || y < MARGIN_TOP || y > MARGIN_TOP + plot_h {
        return None;
    }
    let n = weeks.len();
    let i = if n > 1 {
        (((x - MARGIN_LEFT) / plot_w) * (n - 1) as f64).round() as usize
    } else {
        0
    };
    let (key, v) = &weeks[i.min(n - 1)];
    Some(format!("{}: {}", key, fmt_time(*v)))
}

/// Week-start ISO string under the x position `x` in the weekly chart
/// (y is ignored — brushing selects a week column).
pub fn week_at(w: f64, _h: f64, weeks: &[(String, f64)], x: f64) -> Option<String> {
    if weeks.is_empty() {
        return None;
    }
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    if x < MARGIN_LEFT || x > MARGIN_LEFT + plot_w {
        return None;
    }
    let n = weeks.len();
    let i = if n > 1 {
        (((x - MARGIN_LEFT) / plot_w) * (n - 1) as f64).round() as usize
    } else {
        0
    };
    weeks.get(i.min(n - 1)).map(|(key, _)| key.clone())
}

/// Draw the weekly practice-time trend (`weeks` is sorted by week start).
pub fn weekly(canvas: &dyn Canvas, weeks: &[(String, f64)], theme: &Theme) {
    let (w, h) = canvas.size();
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    let plot_h = (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);
    let x0 = MARGIN_LEFT;
    let y0 = MARGIN_TOP;

    let values: Vec<f64> = weeks.iter().map(|(_, v)| *v).collect();
    let max_value = values.iter().copied().fold(0.0, f64::max);
    let step = draw_grid(canvas, (x0, y0, plot_w, plot_h), max_value, 5, theme);
    let max_step = ((max_value / step).ceil() * step).max(step);

    if weeks.is_empty() {
        return;
    }

    let n = weeks.len() as f64;
    let x = |i: usize| x0 + if n > 1.0 { i as f64 / (n - 1.0) } else { 0.0 } * plot_w;
    let y = |v: f64| y0 + plot_h - (v / max_step) * plot_h;

    // Area under the weekly line (translucent blue).
    let mut area: Vec<(f64, f64)> = Vec::with_capacity(values.len() + 2);
    for (i, v) in values.iter().enumerate() {
        area.push((x(i), y(*v)));
    }
    area.push((x(values.len() - 1), y0 + plot_h));
    area.push((x(0), y0 + plot_h));
    canvas.polygon(&area, "rgba(59,130,246,0.15)");

    // Weekly line + points.
    for (i, v) in values.iter().enumerate() {
        if i > 0 {
            canvas.line(x(i - 1), y(values[i - 1]), x(i), y(*v), BLUE, 3.0, None);
        }
    }
    for (i, v) in values.iter().enumerate() {
        canvas.circle(x(i), y(*v), 3.0, BLUE, true);
    }

    // 7-point rolling average (dashed amber, no points).
    let rolling: Vec<f64> = values
        .iter()
        .enumerate()
        .map(|(i, _)| {
            let start = i.saturating_sub(6);
            let slice = &values[start..=i];
            (slice.iter().sum::<f64>() / slice.len() as f64).round()
        })
        .collect();
    for i in 1..rolling.len() {
        canvas.line(
            x(i - 1),
            y(rolling[i - 1]),
            x(i),
            y(rolling[i]),
            AMBER,
            2.0,
            Some(&[6.0, 4.0]),
        );
    }

    // Legend (top-right).
    let lx = x0 + plot_w;
    canvas.line(lx - 74.0, y0 + 6.0, lx - 56.0, y0 + 6.0, BLUE, 3.0, None);
    canvas.text("Weekly", lx - 52.0, y0 + 6.0, theme.text, 11.0, "left");
    canvas.line(
        lx - 74.0,
        y0 + 20.0,
        lx - 56.0,
        y0 + 20.0,
        AMBER,
        2.0,
        Some(&[6.0, 4.0]),
    );
    canvas.text("7-day avg", lx - 52.0, y0 + 20.0, theme.text, 11.0, "left");

    // x-axis labels (abbreviated MM-DD, skipped when crowded).
    let every = weeks.len().div_ceil(6).max(1);
    for (i, (key, _)) in weeks.iter().enumerate() {
        if i % every == 0 {
            canvas.text(
                short_date(key),
                x(i),
                y0 + plot_h + 8.0,
                theme.muted,
                10.0,
                "center",
            );
        }
    }
}
