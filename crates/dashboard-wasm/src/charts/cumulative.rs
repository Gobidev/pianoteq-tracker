//! Cumulative practice time: an area chart of the running total over the range.

use crate::canvas::Canvas;
use crate::charts::{draw_grid, fmt_time, Theme};

const MARGIN_LEFT: f64 = 52.0;
const MARGIN_RIGHT: f64 = 16.0;
const MARGIN_TOP: f64 = 14.0;
const MARGIN_BOTTOM: f64 = 30.0;

fn plot_area(w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        MARGIN_LEFT,
        MARGIN_TOP,
        (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0),
        (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0),
    )
}

/// Cumulative minutes per week index (first week = its own total).
fn totals(weekly: &[(String, f64)]) -> Vec<f64> {
    weekly
        .iter()
        .scan(0.0, |acc, (_, v)| {
            *acc += v;
            Some(*acc)
        })
        .collect()
}

/// Tooltip for the point under `(x, y)`: week + cumulative total.
pub fn hit_test(w: f64, h: f64, weekly: &[(String, f64)], x: f64, y: f64) -> Option<String> {
    if weekly.is_empty() {
        return None;
    }
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);
    if x < x0 || x > x0 + plot_w || y < y0 || y > y0 + plot_h {
        return None;
    }
    let slot = plot_w / weekly.len() as f64;
    let i = ((x - x0) / slot) as usize;
    if i >= weekly.len() {
        return None;
    }
    let sums = totals(weekly);
    Some(format!("{} — {} total", weekly[i].0, fmt_time(sums[i])))
}

/// Draw the running-total area chart for the current range.
pub fn cumulative(canvas: &dyn Canvas, weekly: &[(String, f64)], theme: &Theme) {
    let (w, h) = canvas.size();
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);

    if weekly.is_empty() {
        canvas.text(
            "No data in this range",
            w / 2.0,
            h / 2.0,
            theme.muted,
            12.0,
            "center",
        );
        return;
    }

    let sums = totals(weekly);
    let max_value = *sums.last().unwrap_or(&0.0);
    let step = draw_grid(canvas, (x0, y0, plot_w, plot_h), max_value, 5, theme);
    let max_step = ((max_value / step).ceil() * step).max(step);

    let n = weekly.len();
    let slot = plot_w / n as f64;
    let pts: Vec<(f64, f64)> = sums
        .iter()
        .enumerate()
        .map(|(i, v)| {
            (
                x0 + i as f64 * slot + slot / 2.0,
                y0 + plot_h - (v / max_step) * plot_h,
            )
        })
        .collect();

    if n > 1 {
        let mut area = Vec::with_capacity(n + 2);
        area.push((pts[0].0, y0 + plot_h));
        area.extend(pts.iter().copied());
        area.push((pts[n - 1].0, y0 + plot_h));
        canvas.polygon(&area, "rgba(124, 156, 247, 0.18)");
        for pair in pts.windows(2) {
            canvas.line(
                pair[0].0, pair[0].1, pair[1].0, pair[1].1, "#7c9cf7", 2.0, None,
            );
        }
    } else {
        canvas.circle(pts[0].0, pts[0].1, 3.0, "#7c9cf7", true);
    }

    let every = n.div_ceil(10).max(1);
    for (i, (week, _)) in weekly.iter().enumerate() {
        if i % every == 0 {
            canvas.text(
                &week[5..],
                pts[i].0,
                y0 + plot_h + 10.0,
                theme.muted,
                9.0,
                "center",
            );
        }
    }
}
