//! Key usage over time: a heatmap of all 88 keys (rows) × weeks (columns),
//! colored by hit count. Rows run high note (C8, top) to low note (A0, bottom).

use crate::canvas::Canvas;
use crate::charts::{fmt_count, short_date, Theme};
use crate::color::key_heat_color;
use tracker_core::{note_name, MIDI_MIN};

const ROWS: usize = 88;
const MARGIN_LEFT: f64 = 40.0;
const MARGIN_RIGHT: f64 = 8.0;
const MARGIN_TOP: f64 = 20.0;
const MARGIN_BOTTOM: f64 = 30.0;

fn plot_area(w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        MARGIN_LEFT,
        MARGIN_TOP,
        (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0),
        (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0),
    )
}

/// Tooltip for the cell under `(x, y)`.
pub fn hit_test(
    w: f64,
    h: f64,
    key_weeks: &[(String, [u64; 88])],
    x: f64,
    y: f64,
) -> Option<String> {
    if key_weeks.is_empty() {
        return None;
    }
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);
    if x < x0 || x > x0 + plot_w || y < y0 || y > y0 + plot_h {
        return None;
    }
    let col = ((x - x0) / (plot_w / key_weeks.len() as f64)) as usize;
    let row = ((y - y0) / (plot_h / ROWS as f64)) as usize;
    if col >= key_weeks.len() || row >= ROWS {
        return None;
    }
    let (week, arr) = &key_weeks[col];
    let count = arr[(ROWS - 1) - row]; // row 0 (top) = highest note
    let midi = MIDI_MIN + (ROWS - 1 - row) as u8;
    if count == 0 {
        Some(format!("{} · {} — no notes", note_name(midi), week))
    } else {
        Some(format!(
            "{} · {} — {} notes",
            note_name(midi),
            week,
            fmt_count(count)
        ))
    }
}

/// Draw the note × week hit-count heatmap. If `highlight` is set (a filtered
/// MIDI note), its row is tinted so it stands out.
pub fn keygrid(
    canvas: &dyn Canvas,
    key_weeks: &[(String, [u64; 88])],
    highlight: Option<u8>,
    theme: &Theme,
) {
    let (w, h) = canvas.size();
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);

    if key_weeks.is_empty() {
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

    let cell_w = plot_w / key_weeks.len() as f64;
    let cell_h = plot_h / ROWS as f64;

    if let Some(midi) = highlight {
        let row = (108 - midi) as usize;
        canvas.fill_rect(
            x0,
            y0 + row as f64 * cell_h,
            plot_w,
            cell_h,
            "rgba(124, 156, 247, 0.18)",
        );
    }

    let max_value = key_weeks
        .iter()
        .map(|(_, arr)| arr.iter().copied().max().unwrap_or(0))
        .max()
        .unwrap_or(1)
        .max(1) as f64;

    // Cells: row 0 (top) is the highest note (midi 108).
    for (col, (_week, arr)) in key_weeks.iter().enumerate() {
        for row in 0..ROWS {
            let count = arr[(ROWS - 1) - row];
            if count == 0 {
                continue; // transparent — the card background shows through
            }
            let t = (count as f64 / max_value).sqrt();
            canvas.fill_rect(
                x0 + col as f64 * cell_w + 0.5,
                y0 + row as f64 * cell_h + 0.5,
                (cell_w - 1.0).max(1.0),
                (cell_h - 1.0).max(1.0),
                &key_heat_color(t),
            );
        }
    }

    // Y labels: octave C's.
    for midi in (24..=108).step_by(12) {
        let row = (108 - midi) as usize;
        canvas.text(
            &note_name(midi),
            x0 - 6.0,
            y0 + (row as f64 + 0.5) * cell_h,
            theme.muted,
            9.0,
            "right",
        );
    }

    // X labels: week start (MM-DD), skipped when crowded.
    let every = key_weeks.len().div_ceil(10).max(1);
    for (col, (week, _)) in key_weeks.iter().enumerate() {
        if col % every == 0 {
            canvas.text(
                short_date(week),
                x0 + (col as f64 + 0.5) * cell_w,
                y0 + plot_h + 10.0,
                theme.muted,
                9.0,
                "center",
            );
        }
    }

    // Legend (bottom-right): "max" square + note.
    let lx = x0 + plot_w;
    let ly = h - 8.0;
    canvas.fill_rect(lx - 96.0, ly - 5.0, 10.0, 10.0, &key_heat_color(1.0));
    canvas.text(
        &format!("max {} notes/week", fmt_count(max_value as u64)),
        lx - 82.0,
        ly,
        theme.muted,
        9.0,
        "left",
    );
}
