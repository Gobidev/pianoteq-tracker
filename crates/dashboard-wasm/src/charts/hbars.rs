//! Horizontal bar chart for the top-10 most-played notes.

use crate::canvas::Canvas;
use crate::charts::Theme;

const COLOR: &str = "#8b5cf6";
const MARGIN_LEFT: f64 = 46.0;
const MARGIN_RIGHT: f64 = 56.0;
const MARGIN_TOP: f64 = 10.0;
const MARGIN_BOTTOM: f64 = 10.0;

/// Tooltip for the bar row under `(x, y)`.
pub fn hit_test(w: f64, h: f64, rows: &[(String, u64)], x: f64, y: f64) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    let plot_h = (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);
    if x < MARGIN_LEFT || x > MARGIN_LEFT + plot_w {
        return None;
    }
    if y < MARGIN_TOP || y > MARGIN_TOP + plot_h {
        return None;
    }
    let n = rows.len() as f64;
    let slot = plot_h / n;
    let i = (((MARGIN_TOP + plot_h) - y) / slot) as usize;
    if i >= rows.len() {
        return None;
    }
    Some(format!("{}: {} hits", rows[i].0, rows[i].1))
}

/// Draw `(label, value)` rows, largest at the bottom (like the previous UI).
pub fn hbars(canvas: &dyn Canvas, rows: &[(String, u64)], theme: &Theme) {
    let (w, h) = canvas.size();
    let plot_w = (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0);
    let plot_h = (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0);

    if rows.is_empty() {
        canvas.text(
            "No notes in this range",
            w / 2.0,
            h / 2.0,
            theme.muted,
            12.0,
            "center",
        );
        return;
    }

    let max_value = rows.iter().map(|(_, v)| *v).max().unwrap_or(1).max(1) as f64;
    let n = rows.len() as f64;
    let slot = plot_h / n;
    let bar_h = (slot * 0.62).clamp(2.0, 26.0);

    for (i, (label, value)) in rows.iter().enumerate() {
        // Row 0 (largest) at the bottom.
        let y = MARGIN_TOP + plot_h - (i as f64 + 0.5) * slot - bar_h / 2.0;
        let bar_w = (*value as f64 / max_value) * plot_w;
        canvas.rounded_rect(MARGIN_LEFT, y, bar_w, bar_h, 4.0, COLOR);
        canvas.text(
            label,
            MARGIN_LEFT - 8.0,
            y + bar_h / 2.0,
            theme.text,
            11.0,
            "right",
        );
        canvas.text(
            &value.to_string(),
            MARGIN_LEFT + bar_w + 6.0,
            y + bar_h / 2.0,
            theme.muted,
            10.0,
            "left",
        );
    }
}
