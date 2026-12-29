//! Cumulative practice chart: running totals of practice time (area + line)
//! and notes played (line), each scaled to its own axis over the same weeks.

use crate::canvas::Canvas;
use crate::charts::{draw_grid, fmt_count, fmt_time, nice_step, short_date, Theme};

const MARGIN_LEFT: f64 = 52.0;
const MARGIN_RIGHT: f64 = 58.0;
const MARGIN_TOP: f64 = 14.0;
const MARGIN_BOTTOM: f64 = 30.0;

const COLOR_MIN: &str = "#7c9cf7";
const COLOR_NOTES: &str = "#f59e0b";

fn plot_area(w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        MARGIN_LEFT,
        MARGIN_TOP,
        (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0),
        (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0),
    )
}

/// Cumulative practice minutes per week (first week = its own total).
fn totals_minutes(weekly: &[(String, f64)]) -> Vec<f64> {
    weekly
        .iter()
        .scan(0.0, |acc, (_, v)| {
            *acc += v;
            Some(*acc)
        })
        .collect()
}

/// Cumulative notes played per week.
fn totals_notes(notes: &[(String, u64)]) -> Vec<u64> {
    notes
        .iter()
        .scan(0u64, |acc, (_, n)| {
            *acc += n;
            Some(*acc)
        })
        .collect()
}

/// Tooltip for the point under `(x, y)`: week + both cumulative totals.
pub fn hit_test(
    w: f64,
    h: f64,
    weekly: &[(String, f64)],
    notes: &[(String, u64)],
    x: f64,
    y: f64,
) -> Option<String> {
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
    let sums = totals_minutes(weekly);
    let nsums = totals_notes(notes);
    Some(format!(
        "{} — {} practice, {} notes",
        weekly[i].0,
        fmt_time(sums[i]),
        fmt_count(nsums.get(i).copied().unwrap_or(0))
    ))
}

/// Draw the running-total chart (minutes on the left axis, notes on the right).
pub fn cumulative(
    canvas: &dyn Canvas,
    weekly: &[(String, f64)],
    notes: &[(String, u64)],
    theme: &Theme,
) {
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

    let n = weekly.len();
    let sums = totals_minutes(weekly);
    let nsums = totals_notes(notes);
    let max_value = *sums.last().unwrap_or(&0.0);
    let max_notes = *nsums.last().unwrap_or(&0) as f64;

    // Left axis: practice minutes grid + labels.
    let step = draw_grid(canvas, (x0, y0, plot_w, plot_h), max_value, 5, theme);
    let max_step = ((max_value / step).ceil() * step).max(step);

    // Right axis: notes ticks at the same gridline heights as the left axis.
    let note_step = nice_step(max_notes, 5);
    let max_note_step = ((max_notes / note_step).ceil() * note_step).max(note_step);
    let ticks = (max_step / step).ceil() as i64;
    for i in 0..=ticks {
        let frac = i as f64 * step / max_step;
        let y = y0 + plot_h - frac * plot_h;
        let v = (frac * max_note_step).round() as u64;
        canvas.text(
            &fmt_count(v),
            x0 + plot_w + 6.0,
            y,
            theme.muted,
            11.0,
            "left",
        );
    }

    let slot = plot_w / n as f64;
    let px = |i: usize| x0 + i as f64 * slot + slot / 2.0;

    // Minutes: filled area + line on the left scale.
    let m_pts: Vec<(f64, f64)> = sums
        .iter()
        .enumerate()
        .map(|(i, v)| (px(i), y0 + plot_h - (v / max_step) * plot_h))
        .collect();
    if n > 1 {
        let mut area = Vec::with_capacity(n + 2);
        area.push((m_pts[0].0, y0 + plot_h));
        area.extend(m_pts.iter().copied());
        area.push((m_pts[n - 1].0, y0 + plot_h));
        canvas.polygon(&area, "rgba(124, 156, 247, 0.18)");
        for pair in m_pts.windows(2) {
            canvas.line(
                pair[0].0, pair[0].1, pair[1].0, pair[1].1, COLOR_MIN, 2.0, None,
            );
        }
    } else {
        canvas.circle(m_pts[0].0, m_pts[0].1, 3.0, COLOR_MIN, true);
    }

    // Notes: line on the right scale.
    let note_pts: Vec<(f64, f64)> = nsums
        .iter()
        .enumerate()
        .map(|(i, v)| (px(i), y0 + plot_h - (*v as f64 / max_note_step) * plot_h))
        .collect();
    if n > 1 {
        for pair in note_pts.windows(2) {
            canvas.line(
                pair[0].0,
                pair[0].1,
                pair[1].0,
                pair[1].1,
                COLOR_NOTES,
                2.0,
                None,
            );
        }
    } else {
        canvas.circle(note_pts[0].0, note_pts[0].1, 3.0, COLOR_NOTES, true);
    }

    // Legend.
    let ly = y0 + 8.0;
    let mut lx = x0 + 8.0;
    canvas.line(lx, ly, lx + 12.0, ly, COLOR_MIN, 2.0, None);
    canvas.text("practice", lx + 16.0, ly, theme.text, 10.0, "left");
    lx += 74.0;
    canvas.line(lx, ly, lx + 12.0, ly, COLOR_NOTES, 2.0, None);
    canvas.text("notes", lx + 16.0, ly, theme.text, 10.0, "left");

    let every = n.div_ceil(10).max(1);
    for (i, (week, _)) in weekly.iter().enumerate() {
        if i % every == 0 {
            canvas.text(
                short_date(week),
                px(i),
                y0 + plot_h + 10.0,
                theme.muted,
                9.0,
                "center",
            );
        }
    }
}
