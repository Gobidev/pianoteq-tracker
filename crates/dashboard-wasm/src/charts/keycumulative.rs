//! Cumulative practice per key: a line for every key's running total of
//! practice minutes over the range buckets (weeks normally, days in
//! fullscreen). The most-practiced keys are drawn in distinct colors so the
//! chart stays readable with 88 overlapping curves.

use crate::canvas::Canvas;
use crate::charts::{draw_grid, fmt_time, nice_step, Theme};
use tracker_core::{note_name, MIDI_MIN};

const NUM_KEYS: usize = 88;
const MARGIN_LEFT: f64 = 44.0;
const MARGIN_RIGHT: f64 = 16.0;
const MARGIN_TOP: f64 = 18.0;
const MARGIN_BOTTOM: f64 = 30.0;

const TOP_N: usize = 8;
const PALETTE: [&str; TOP_N] = [
    "#7c9cf7", "#f59e0b", "#34d399", "#f472b6", "#a78bfa", "#22d3ee", "#fb923c", "#a3e635",
];
const GRAY: &str = "rgba(148, 163, 184, 0.35)";

fn plot_area(w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        MARGIN_LEFT,
        MARGIN_TOP,
        (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0),
        (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0),
    )
}

/// Cumulative practice minutes per key across the bucket series.
fn cumulative(series: &[(String, [f64; 88])]) -> Vec<[f64; 88]> {
    let mut running = [0.0f64; NUM_KEYS];
    let mut rows = Vec::with_capacity(series.len());
    for (_, arr) in series {
        for (i, v) in arr.iter().enumerate() {
            running[i] += *v;
        }
        rows.push(running);
    }
    rows
}

/// Largest cumulative value across all keys (the chart's y max).
fn max_total(rows: &[[f64; 88]]) -> f64 {
    rows.last()
        .map(|r| r.iter().copied().fold(0.0, f64::max))
        .unwrap_or(0.0)
}

/// Index of the nearest key under `(x, y)` within the hit radius, or `None`
/// when the cursor is outside the plot area or no line is near enough.
pub fn hit_key(w: f64, h: f64, series: &[(String, [f64; 88])], x: f64, y: f64) -> Option<usize> {
    if series.is_empty() {
        return None;
    }
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);
    if x < x0 || x > x0 + plot_w || y < y0 || y > y0 + plot_h {
        return None;
    }
    let rows = cumulative(series);
    let max_val = max_total(&rows);
    let step = nice_step(max_val, 5);
    let max_step = ((max_val / step).ceil() * step).max(step);

    let n = series.len();
    let slot = plot_w / n as f64;
    let i = (((x - x0) / slot) as usize).min(n - 1);
    let mut best: Option<(f64, usize)> = None;
    for (k, v) in rows[i].iter().enumerate() {
        let py = y0 + plot_h - (*v / max_step) * plot_h;
        let d = (py - y).abs();
        if d <= 14.0 && best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, k));
        }
    }
    best.map(|(_, k)| k)
}

/// Tooltip for the point under `(x, y)`: the nearest key's cumulative total.
pub fn hit_test(w: f64, h: f64, series: &[(String, [f64; 88])], x: f64, y: f64) -> Option<String> {
    let rows = cumulative(series);
    let n = series.len();
    if n == 0 {
        return None;
    }
    let (x0, _y0, plot_w, _plot_h) = plot_area(w, h);
    let slot = plot_w / n as f64;
    let i = (((x - x0) / slot) as usize).min(n - 1);
    hit_key(w, h, series, x, y).map(|k| {
        format!(
            "{} — {} — {}",
            note_name(MIDI_MIN + k as u8),
            series[i].0,
            fmt_time(rows[i][k])
        )
    })
}

/// Draw every key's cumulative practice line for the passed bucket series.
/// When `hover_key` is `Some(k)`, that key's line is drawn last (on top) and
/// thicker, and is given a palette color even if it is normally muted gray.
pub fn keycumulative(
    canvas: &dyn Canvas,
    series: &[(String, [f64; 88])],
    theme: &Theme,
    hover_key: Option<usize>,
) {
    let (w, h) = canvas.size();
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);

    if series.is_empty() {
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

    let rows = cumulative(series);
    let max_val = max_total(&rows);
    let step = draw_grid(canvas, (x0, y0, plot_w, plot_h), max_val, 5, theme);
    let max_step = ((max_val / step).ceil() * step).max(step);

    let n = series.len();
    let slot = plot_w / n as f64;
    let px = |i: usize| x0 + i as f64 * slot + slot / 2.0;

    // Rank keys by final cumulative practice, descending.
    let mut order: Vec<usize> = (0..NUM_KEYS).collect();
    order.sort_by(|&a, &b| {
        rows[n - 1][b]
            .partial_cmp(&rows[n - 1][a])
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let top: Vec<usize> = order.into_iter().take(TOP_N).collect();

    let color_for = |k: usize| -> &'static str {
        if top.contains(&k) {
            PALETTE[top.iter().position(|&t| t == k).unwrap()]
        } else if hover_key == Some(k) {
            PALETTE[k % TOP_N]
        } else {
            GRAY
        }
    };

    let draw_key = |k: usize, width: f64| {
        let color = color_for(k);
        if n > 1 {
            for i in 0..n - 1 {
                let (ax, ay) = (px(i), y0 + plot_h - (rows[i][k] / max_step) * plot_h);
                let (bx, by) = (
                    px(i + 1),
                    y0 + plot_h - (rows[i + 1][k] / max_step) * plot_h,
                );
                canvas.line(ax, ay, bx, by, color, width, None);
            }
        } else {
            canvas.circle(
                px(0),
                y0 + plot_h - (rows[0][k] / max_step) * plot_h,
                2.0,
                color,
                true,
            );
        }
    };

    // Muted keys first, then the top-N in palette colors (so they read on
    // top), then the hovered key last and thicker so it always stands out.
    for pass in [false, true] {
        for k in 0..NUM_KEYS {
            if hover_key == Some(k) {
                continue;
            }
            if top.contains(&k) != pass {
                continue;
            }
            draw_key(k, 1.5);
        }
    }
    if let Some(k) = hover_key {
        draw_key(k, 3.0);
    }

    // Legend: top-N keys with color swatches.
    let ly = y0 + 8.0;
    let mut lx = x0 + 8.0;
    for (idx, k) in top.iter().enumerate() {
        canvas.line(lx, ly, lx + 10.0, ly, PALETTE[idx], 2.0, None);
        canvas.text(
            &note_name(MIDI_MIN + *k as u8),
            lx + 13.0,
            ly,
            theme.text,
            9.0,
            "left",
        );
        lx += 32.0;
    }

    let every = n.div_ceil(10).max(1);
    for (i, (label, _)) in series.iter().enumerate() {
        if i % every == 0 {
            canvas.text(
                &label[5..],
                px(i),
                y0 + plot_h + 10.0,
                theme.muted,
                9.0,
                "center",
            );
        }
    }
}
