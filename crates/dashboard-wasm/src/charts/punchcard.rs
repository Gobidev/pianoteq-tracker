//! Punchcard heatmap: day-of-week × hour of day.

use crate::canvas::Canvas;
use crate::charts::{fmt_time, Theme};
use crate::color::punchcard_color;

const DAYS: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];
const MARGIN_LEFT: f64 = 52.0;
const MARGIN_RIGHT: f64 = 16.0;
const MARGIN_TOP: f64 = 16.0;
const MARGIN_BOTTOM: f64 = 34.0;

/// Tooltip for the grid cell under `(x, y)`.
pub fn hit_test(w: f64, h: f64, grid: &[[f64; 24]; 7], x: f64, y: f64) -> Option<String> {
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    let plot_h = (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);
    if x < MARGIN_LEFT || x > MARGIN_LEFT + plot_w || y < MARGIN_TOP || y > MARGIN_TOP + plot_h {
        return None;
    }
    let hh = ((x - MARGIN_LEFT) / (plot_w / 24.0)) as usize;
    let r = ((y - MARGIN_TOP) / (plot_h / 7.0)) as usize;
    if hh >= 24 || r >= 7 {
        return None;
    }
    let minutes = grid[r][hh];
    Some(format!("{} at {}:00 — {}", DAYS[r], hh, fmt_time(minutes)))
}

/// Draw a 7×24 practice-time heatmap. `grid[r][h]` is minutes for weekday `r`
/// (Monday = 0) at hour `h`.
pub fn punchcard(canvas: &dyn Canvas, grid: &[[f64; 24]; 7], theme: &Theme) {
    let (w, h) = canvas.size();
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    let plot_h = (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);

    let cell_w = plot_w / 24.0;
    let cell_h = plot_h / 7.0;
    let max_value = grid.iter().flatten().copied().fold(0.0, f64::max);

    // Day labels.
    for (r, label) in DAYS.iter().enumerate() {
        canvas.text(
            label,
            MARGIN_LEFT - 8.0,
            MARGIN_TOP + (r as f64 + 0.5) * cell_h,
            theme.text,
            11.0,
            "right",
        );
    }

    for (r, row) in grid.iter().enumerate() {
        for (hh, v) in row.iter().enumerate() {
            let color: String = if *v <= 0.0 {
                theme.punch_empty.to_string()
            } else {
                punchcard_color(v / max_value)
            };
            canvas.fill_rect(
                MARGIN_LEFT + hh as f64 * cell_w + 1.0,
                MARGIN_TOP + r as f64 * cell_h + 1.0,
                (cell_w - 2.0).max(1.0),
                (cell_h - 2.0).max(1.0),
                &color,
            );
        }
    }

    // Hour labels (every 3 hours).
    for hh in (0..24).step_by(3) {
        canvas.text(
            &format!("{}", hh),
            MARGIN_LEFT + (hh as f64 + 0.5) * cell_w,
            MARGIN_TOP + plot_h + 10.0,
            theme.muted,
            10.0,
            "center",
        );
    }
    canvas.text(
        "0",
        MARGIN_LEFT,
        MARGIN_TOP + plot_h + 10.0,
        theme.muted,
        10.0,
        "left",
    );
    canvas.text(
        "24",
        MARGIN_LEFT + plot_w,
        MARGIN_TOP + plot_h + 10.0,
        theme.muted,
        10.0,
        "right",
    );

    // Gradient legend.
    let lw = (plot_w * 0.5).min(220.0);
    let lx = MARGIN_LEFT + (plot_w - lw) / 2.0;
    let ly = h - 14.0;
    const STOPS: usize = 12;
    for i in 0..STOPS {
        let t = i as f64 / (STOPS - 1) as f64;
        canvas.fill_rect(
            lx + i as f64 * lw / STOPS as f64,
            ly - 4.0,
            lw / STOPS as f64 + 0.5,
            6.0,
            &punchcard_color(t),
        );
    }
    canvas.text("0m", lx, ly + 8.0, theme.muted, 9.0, "left");
    canvas.text("max", lx + lw, ly + 8.0, theme.muted, 9.0, "right");
}
