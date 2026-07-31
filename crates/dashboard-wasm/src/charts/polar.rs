//! Time-of-day polar/clock bar chart.

use std::f64::consts::TAU;

use crate::canvas::Canvas;
use crate::charts::{fmt_time, Theme};

const COLOR: &str = "#6366f1";

const HOURS: [&str; 24] = [
    "12a", "1a", "2a", "3a", "4a", "5a", "6a", "7a", "8a", "9a", "10a", "11a", "12p", "1p", "2p",
    "3p", "4p", "5p", "6p", "7p", "8p", "9p", "10p", "11p",
];

fn geometry(w: f64, h: f64) -> (f64, f64, f64, f64, f64) {
    let (cx, cy) = (w / 2.0, h / 2.0 + 6.0);
    let max_r = (w.min(h) / 2.0 * 0.74).max(20.0);
    (cx, cy, max_r * 0.20, max_r * 0.84, max_r)
}

/// Tooltip for the polar segment under `(x, y)`.
pub fn hit_test(w: f64, h: f64, hourly: &[f64; 24], x: f64, y: f64) -> Option<String> {
    let (cx, cy, r_in, r_max, _) = geometry(w, h);
    let dx = x - cx;
    let dy = y - cy;
    let dist = (dx * dx + dy * dy).sqrt();
    if dist < r_in || dist > r_max {
        return None;
    }
    let a = dy.atan2(dx);
    let slot = TAU / 24.0;
    let i = ((-a - std::f64::consts::FRAC_PI_2) / slot).round() as i64;
    let i = i.rem_euclid(24) as usize;
    Some(format!("{} — {}", HOURS[i], fmt_time(hourly[i])))
}

/// Draw the 24-hour practice-time polar bars.
pub fn polar(canvas: &dyn Canvas, hourly: &[f64; 24], theme: &Theme) {
    let (w, h) = canvas.size();
    let (cx, cy, r_in, r_max, _) = geometry(w, h);
    let max_value = hourly.iter().copied().fold(0.0, f64::max);

    // Grid rings at 50% and 100%.
    for t in [0.5, 1.0] {
        canvas.arc(cx, cy, r_in + (r_max - r_in) * t, 0.0, TAU, theme.grid, 1.0);
    }

    let slot = TAU / 24.0;
    let bar_span = slot * 0.78;
    for (i, &v) in hourly.iter().enumerate() {
        // Hour 0 at the top, advancing counter-clockwise.
        let a = -std::f64::consts::FRAC_PI_2 - i as f64 * slot;
        if v > 0.0 {
            let r_out = if max_value > 0.0 {
                r_in + (v / max_value) * (r_max - r_in)
            } else {
                r_in
            };
            canvas.sector(
                cx,
                cy,
                r_in,
                r_out,
                a - bar_span / 2.0,
                a + bar_span / 2.0,
                COLOR,
            );
        } else {
            // Bare ring so every hour is visible.
            canvas.arc(
                cx,
                cy,
                r_in,
                a - bar_span / 2.0,
                a + bar_span / 2.0,
                "#c7d2fe",
                3.0,
            );
        }
    }

    // Hour labels (every other hour, horizontally placed).
    for (i, label) in HOURS.iter().enumerate().step_by(2) {
        let a = -std::f64::consts::FRAC_PI_2 - i as f64 * slot;
        let (lx, ly) = (cx + (r_max + 14.0) * a.cos(), cy + (r_max + 14.0) * a.sin());
        let align = if a.cos().abs() < 0.2 {
            "center"
        } else if a.cos() < 0.0 {
            "right"
        } else {
            "left"
        };
        canvas.text(label, lx, ly, theme.muted, 10.0, align);
    }
}
