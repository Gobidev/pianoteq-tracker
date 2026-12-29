//! Vertical bar charts (day-of-week, monthly).

use crate::canvas::Canvas;
use crate::charts::{draw_grid, fmt_time, Theme};

const MARGIN_LEFT: f64 = 52.0;
const MARGIN_RIGHT: f64 = 16.0;
const MARGIN_TOP: f64 = 14.0;
const MARGIN_BOTTOM: f64 = 34.0;

fn plot_area(w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        MARGIN_LEFT,
        MARGIN_TOP,
        (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0),
        (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0),
    )
}

/// Tooltip for the bar column under `(x, y)`.
pub fn hit_test(
    w: f64,
    h: f64,
    labels: &[String],
    values: &[f64],
    x: f64,
    y: f64,
) -> Option<String> {
    if values.is_empty() {
        return None;
    }
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);
    if x < x0 || x > x0 + plot_w || y < y0 || y > y0 + plot_h {
        return None;
    }
    let slot = plot_w / values.len() as f64;
    let i = ((x - x0) / slot) as usize;
    let value = values.get(i)?;
    let label = labels.get(i).map(String::as_str).unwrap_or("");
    Some(format!("{}: {}", label, fmt_time(*value)))
}

/// Draw a labeled vertical bar chart.
pub fn vertical(
    canvas: &dyn Canvas,
    labels: &[String],
    values: &[f64],
    color: &str,
    theme: &Theme,
) {
    let (w, h) = canvas.size();
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);

    let max_value = values.iter().copied().fold(0.0, f64::max);
    let step = draw_grid(canvas, (x0, y0, plot_w, plot_h), max_value, 5, theme);
    let max_step = ((max_value / step).ceil() * step).max(step);

    if values.is_empty() {
        return;
    }
    let slot = plot_w / values.len() as f64;
    let bar_w = (slot * 0.6).clamp(2.0, 60.0);
    let every = values.len().div_ceil(8).max(1);

    for (i, v) in values.iter().enumerate() {
        let x = x0 + i as f64 * slot + (slot - bar_w) / 2.0;
        let bar_h = if max_step > 0.0 {
            (*v / max_step) * plot_h
        } else {
            0.0
        };
        if bar_h > 0.0 {
            canvas.rounded_rect(x, y0 + plot_h - bar_h, bar_w, bar_h, 4.0, color);
        }
        if i % every == 0 {
            if let Some(label) = labels.get(i) {
                canvas.text(
                    label,
                    x + bar_w / 2.0,
                    y0 + plot_h + 8.0,
                    theme.muted,
                    10.0,
                    "center",
                );
            }
        }
    }
}
