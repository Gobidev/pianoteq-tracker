//! 1-year practice-time calendar heatmap (GitHub-contribution style).

use std::collections::HashMap;

use chrono::{Datelike, Duration, NaiveDate};

use crate::canvas::Canvas;
use crate::charts::{fmt_time, Theme};
use crate::color::{calendar_color, calendar_color_scaled};

const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

fn dow(date: NaiveDate) -> i64 {
    date.weekday().num_days_from_monday() as i64
}

/// Date window displayed by the calendar (inclusive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl Window {
    /// Default view: the 365-day window ending at the most recent record.
    pub fn latest(days: &[(String, f64)]) -> Option<Self> {
        let (last_date, _) = days.last()?;
        let end = NaiveDate::parse_from_str(last_date, "%Y-%m-%d").ok()?;
        Some(Self {
            start: end - Duration::days(364),
            end,
        })
    }

    /// Full calendar year, January 1 through December 31.
    pub fn year(year: i32) -> Option<Self> {
        Some(Self {
            start: NaiveDate::from_ymd_opt(year, 1, 1)?,
            end: NaiveDate::from_ymd_opt(year, 12, 31)?,
        })
    }
}

struct GridGeom {
    x0: f64,
    y0: f64,
    cell: f64,
    cols: usize,
    start_monday: NaiveDate,
    start: NaiveDate,
    end: NaiveDate,
}

/// Shared geometry for the calendar grid. Used by both drawing and hit-testing.
fn geometry(w: f64, h: f64, window: Window) -> GridGeom {
    let start = window.start;
    let end = window.end;
    let start_monday = start - Duration::days(dow(start));
    let cols = ((end - start_monday).num_days() / 7) as usize + 1;

    let margin_left = 34.0;
    let margin_right = 8.0;
    let margin_top = 22.0;
    let margin_bottom = 8.0;
    let avail_w = (w - margin_left - margin_right).max(1.0);
    let avail_h = (h - margin_top - margin_bottom).max(1.0);
    let cell = (avail_w / cols as f64).min(avail_h / 7.0).floor().max(2.0);
    let x0 = margin_left + (avail_w - cols as f64 * cell) / 2.0;
    GridGeom {
        x0,
        y0: margin_top,
        cell,
        cols,
        start_monday,
        start,
        end,
    }
}

/// ISO date string under `(x, y)`, if any.
pub fn date_at(w: f64, h: f64, window: Window, x: f64, y: f64) -> Option<String> {
    cell_rect(w, h, window, x, y).map(|(_, _, _, _, d)| d)
}

/// Pixel rect (x, y, w, h) + ISO date of the cell under `(x, y)`, if any. Feeds
/// the JS hover/drag highlight overlay, which draws the same geometry as the
/// rendered squares.
pub fn cell_rect(
    w: f64,
    h: f64,
    window: Window,
    x: f64,
    y: f64,
) -> Option<(f64, f64, f64, f64, String)> {
    let g = geometry(w, h, window);
    if x < g.x0 || y < g.y0 {
        return None;
    }
    let c = ((x - g.x0) / g.cell) as i64;
    let r = ((y - g.y0) / g.cell) as i64;
    if c < 0 || c >= g.cols as i64 || !(0..7).contains(&r) {
        return None;
    }
    let date = g.start_monday + Duration::days(7 * c + r);
    if date < g.start || date > g.end {
        return None;
    }
    Some((
        g.x0 + c as f64 * g.cell,
        g.y0 + r as f64 * g.cell,
        g.cell,
        g.cell,
        date.format("%Y-%m-%d").to_string(),
    ))
}

/// Rect + ISO date for every visible cell in the calendar window, in
/// column-major order. Feeds the JS drag-to-select overlay, which highlights
/// exactly the cells whose dates fall between the brushed start and end dates.
pub fn cells(w: f64, h: f64, window: Window) -> Vec<(String, f64, f64, f64, f64)> {
    let g = geometry(w, h, window);
    let mut out = Vec::with_capacity(370);
    for c in 0..g.cols as i64 {
        let week_start = g.start_monday + Duration::days(7 * c);
        for r in 0..7i64 {
            let date = week_start + Duration::days(r);
            if date < g.start || date > g.end {
                continue;
            }
            out.push((
                date.format("%Y-%m-%d").to_string(),
                g.x0 + c as f64 * g.cell,
                g.y0 + r as f64 * g.cell,
                g.cell,
                g.cell,
            ));
        }
    }
    out
}

/// Tooltip for the cell under `(x, y)`: date + practice minutes.
pub fn hit_test(
    w: f64,
    h: f64,
    days: &[(String, f64)],
    window: Window,
    x: f64,
    y: f64,
) -> Option<String> {
    let (_, _, _, _, key) = cell_rect(w, h, window, x, y)?;
    let minutes = days
        .iter()
        .find(|(d, _)| *d == key)
        .map(|(_, m)| *m)
        .unwrap_or(0.0);
    Some(format!("{} — {}", key, fmt_time(minutes)))
}

/// Maximum practice minutes among days inside `window` (ISO dates compare
/// lexically). Key-filtered color scaling must use the visible window only.
fn window_max(days: &[(String, f64)], window: Window) -> f64 {
    let start = window.start.format("%Y-%m-%d").to_string();
    let end = window.end.format("%Y-%m-%d").to_string();
    days.iter()
        .filter(|(d, _)| d.as_str() >= start.as_str() && d.as_str() <= end.as_str())
        .map(|(_, m)| *m)
        .fold(0.0, f64::max)
}

/// Draw a heatmap for `window` (the latest 365 days by default, or a full
/// calendar year). When `rescale` is set (key filter active) the color buckets
/// are scaled to the strongest day in the visible window so sparse per-key
/// minutes still span the full ramp.
pub fn calendar(
    canvas: &dyn Canvas,
    days: &[(String, f64)],
    rescale: bool,
    theme: &Theme,
    window: Option<Window>,
) {
    let (w, h) = canvas.size();
    let Some(window) = window else {
        canvas.text("No data", w / 2.0, h / 2.0, theme.muted, 12.0, "center");
        return;
    };
    let g = geometry(w, h, window);

    let by_day: HashMap<&str, f64> = days.iter().map(|(d, m)| (d.as_str(), *m)).collect();
    let max_value = window_max(days, window);
    let gap = if g.cell >= 4.0 { 2.0 } else { 1.0 };

    // Weekday labels on the left.
    for (i, label) in ["Mon", "Wed", "Fri"].iter().enumerate() {
        canvas.text(
            label,
            g.x0 - 8.0,
            g.y0 + i as f64 * 2.0 * g.cell + g.cell,
            theme.muted,
            10.0,
            "right",
        );
    }

    // Month labels + cells.
    let mut last_label_col = i64::MIN;
    for c in 0..g.cols {
        let week_start = g.start_monday + Duration::days(7 * c as i64);
        if week_start.day() <= 7 && c as i64 - last_label_col >= 1 {
            canvas.text(
                MONTHS[(week_start.month() - 1) as usize],
                g.x0 + c as f64 * g.cell,
                g.y0 - 8.0,
                theme.muted,
                10.0,
                "center",
            );
            last_label_col = c as i64;
        }
        for r in 0..7usize {
            let date = week_start + Duration::days(r as i64);
            if date < g.start || date > g.end {
                continue;
            }
            let key = date.format("%Y-%m-%d").to_string();
            let minutes = by_day.get(key.as_str()).copied().unwrap_or(0.0);
            let color = if minutes <= 0.0 {
                theme.heat_empty
            } else if rescale {
                calendar_color_scaled(minutes, max_value)
            } else {
                calendar_color(minutes)
            };
            canvas.fill_rect(
                g.x0 + c as f64 * g.cell + gap / 2.0,
                g.y0 + r as f64 * g.cell + gap / 2.0,
                g.cell - gap,
                g.cell - gap,
                color,
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{cells, date_at, window_max, Window};
    use chrono::NaiveDate;

    #[test]
    fn year_window_covers_full_year() {
        let window = Window::year(2026).unwrap();
        let c = cells(900.0, 200.0, window);
        assert_eq!(c.len(), 365);
        assert_eq!(c.first().unwrap().0, "2026-01-01");
        assert_eq!(c.last().unwrap().0, "2026-12-31");

        let leap = Window::year(2024).unwrap();
        assert_eq!(cells(900.0, 200.0, leap).len(), 366);

        // Hit-testing and cell geometry share the same coordinate system.
        let (d, x, y, w, h) = c[c.len() / 2].clone();
        assert_eq!(
            date_at(900.0, 200.0, window, x + w / 2.0, y + h / 2.0).as_deref(),
            Some(d.as_str())
        );

        // No hit outside the year.
        let start = NaiveDate::from_ymd_opt(2025, 12, 31).unwrap();
        let prev = Window { start, end: start };
        let prev_cells = cells(900.0, 200.0, prev);
        assert_eq!(prev_cells.len(), 1);
        assert_eq!(date_at(900.0, 200.0, prev, -10.0, 0.0), None);
    }

    #[test]
    fn latest_window_ends_at_last_day() {
        let days = vec![("2026-04-02".to_string(), 1.0)];
        let window = Window::latest(&days).unwrap();
        assert_eq!(window.end, NaiveDate::from_ymd_opt(2026, 4, 2).unwrap());
        assert_eq!(window.start, NaiveDate::from_ymd_opt(2025, 4, 3).unwrap());
        assert_eq!(cells(900.0, 200.0, window).len(), 365);
        assert!(Window::latest(&[]).is_none());
    }

    #[test]
    fn window_max_only_uses_visible_days() {
        let days = vec![
            ("2025-12-31".to_string(), 100.0),
            ("2026-01-01".to_string(), 5.0),
            ("2026-06-01".to_string(), 20.0),
            ("2026-12-31".to_string(), 8.0),
            ("2027-01-01".to_string(), 90.0),
        ];
        let window = Window::year(2026).unwrap();
        assert_eq!(window_max(&days, window), 20.0);
        let rolling = Window::latest(&days).unwrap();
        assert_eq!(rolling.end, NaiveDate::from_ymd_opt(2027, 1, 1).unwrap());
        assert_eq!(window_max(&days, rolling), 90.0);
    }
}
