//! Chart drawing. Each module is a pure function over `&dyn Canvas`.

pub mod bars;
pub mod calendar;
pub mod cumulative;
pub mod hbars;
pub mod histogram;
pub mod keycumulative;
pub mod keygrid;
pub mod line;
pub mod polar;
pub mod punchcard;

use crate::canvas::Canvas;
use crate::data::RangeStats;
use crate::App;

/// Theme-aware chrome colors (axis text, grid lines, empty heatmap cells).
/// Data series colors (calendar greens, punchcard ramp, bar fills) are shared
/// across themes and chosen for contrast on both.
#[derive(Debug, Clone, Copy)]
pub struct Theme {
    /// Primary label text (legends, emphasized labels).
    pub text: &'static str,
    /// Secondary/muted text (axis ticks, placeholders).
    pub muted: &'static str,
    /// Faint grid lines.
    pub grid: &'static str,
    /// Zero-value cell in the calendar heatmap.
    pub heat_empty: &'static str,
    /// Zero-value cell in the punchcard heatmap.
    pub punch_empty: &'static str,
}

impl Theme {
    pub fn new(dark: bool) -> Self {
        if dark {
            Theme {
                text: "#e5e7eb",
                muted: "#94a3b8",
                grid: "#334155",
                heat_empty: "#2d333b",
                punch_empty: "#2d333b",
            }
        } else {
            Theme {
                text: "#374151",
                muted: "#6b7280",
                grid: "#e5e7eb",
                heat_empty: "#ebedf0",
                punch_empty: "#f6faaa",
            }
        }
    }
}

/// Format a note/event count with thousands separators.
pub fn fmt_count(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// Format minutes the way the previous JS `formatTime` did, except sub-minute
/// values (possible under a sparse key filter) are shown in seconds.
pub fn fmt_time(minutes: f64) -> String {
    if minutes <= 0.0 {
        return "0m".to_string();
    }
    if minutes < 1.0 {
        return format!("{}s", (minutes * 60.0).round() as i64);
    }
    let total_minutes = minutes.round() as i64;
    if total_minutes >= 60 {
        let h = total_minutes / 60;
        let m = total_minutes % 60;
        return if m > 0 {
            format!("{}h {}m", h, m)
        } else {
            format!("{}h", h)
        };
    }
    format!("{}m", total_minutes)
}

/// Abbreviated `MM-DD` date for an ISO `YYYY-MM-DD` label.
pub fn short_date(iso: &str) -> &str {
    iso.get(5..).unwrap_or(iso)
}

/// Pick a clean axis step (1/2/5 × 10^k) so that `max / step` ≈ target ticks.
/// Steps below one (minutes) are allowed so sparsely key-filtered charts scale
/// to their real (sub-minute) maximums.
pub fn nice_step(max_value: f64, target_ticks: usize) -> f64 {
    if max_value <= 0.0 {
        return 1.0;
    }
    let raw = max_value / target_ticks.max(1) as f64;
    let mag = 10f64.powf(raw.log10().floor());
    let norm = raw / mag;
    let nice = if norm < 1.5 {
        1.0
    } else if norm < 3.0 {
        2.0
    } else if norm < 7.0 {
        5.0
    } else {
        10.0
    };
    (nice * mag).max(1e-9)
}

/// Draw faint horizontal gridlines + y-axis labels; returns the step used.
pub fn draw_grid(
    canvas: &dyn Canvas,
    plot: (f64, f64, f64, f64),
    max_value: f64,
    target_ticks: usize,
    theme: &Theme,
) -> f64 {
    let (x0, y0, _w, h) = plot;
    let step = nice_step(max_value, target_ticks);
    if max_value <= 0.0 {
        canvas.text(&fmt_time(0.0), x0 - 6.0, y0 + h, theme.muted, 11.0, "right");
        return step;
    }
    let max_step = ((max_value / step).ceil() * step).max(step);
    let n = (max_step / step).ceil() as i64;
    for i in 0..=n {
        let v = i as f64 * step;
        let y = y0 + h - (v / max_step) * h;
        if i > 0 {
            canvas.line(x0, y, x0 + plot.2, y, theme.grid, 1.0, None);
        }
        canvas.text(&fmt_time(v), x0 - 6.0, y, theme.muted, 11.0, "right");
    }
    step
}

/// Tooltip text for the chart under `(x, y)`, or `None` outside any data area.
/// `focused` is the canvas id currently expanded to fill the tab (or `""`);
/// the cumulative charts use their daily series when focused and weekly
/// otherwise.
#[allow(clippy::too_many_arguments)]
pub fn hit_test(
    id: &str,
    focused: &str,
    w: f64,
    h: f64,
    stats: &RangeStats,
    daily: &[(String, f64)],
    monthly: &[(String, f64)],
    sessions_secs: &[u32],
    calendar_window: Option<calendar::Window>,
    x: f64,
    y: f64,
) -> Option<String> {
    match id {
        "timeOfDayChart" => polar::hit_test(w, h, &stats.time_of_day, x, y),
        "dayOfWeekChart" => {
            let labels: Vec<String> = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            bars::hit_test(w, h, &labels, &stats.day_of_week, x, y)
        }
        "calendarChart" => {
            calendar_window.and_then(|window| calendar::hit_test(w, h, daily, window, x, y))
        }
        "punchcardChart" => punchcard::hit_test(w, h, &stats.punchcard, x, y),
        "topNotesChart" => hbars::hit_test(w, h, &stats.top_notes, x, y),
        "keyTrendChart" => keygrid::hit_test(w, h, &stats.key_weeks, x, y),
        "weeklyChart" => line::hit_test(w, h, &stats.weekly, x, y),
        "monthlyChart" => {
            let labels: Vec<String> = monthly.iter().map(|(m, _)| m.clone()).collect();
            let values: Vec<f64> = monthly.iter().map(|(_, v)| *v).collect();
            bars::hit_test(w, h, &labels, &values, x, y)
        }
        "cumulativeChart" => {
            let (series, notes) = if focused == "cumulativeChart" {
                (&stats.daily, &stats.daily_notes)
            } else {
                (&stats.weekly, &stats.weekly_notes)
            };
            cumulative::hit_test(w, h, series, notes, x, y)
        }
        "keyCumulativeChart" => {
            let series = if focused == "keyCumulativeChart" {
                &stats.key_days_minutes
            } else {
                &stats.key_weeks_minutes
            };
            keycumulative::hit_test(w, h, series, x, y)
        }
        "histogramChart" => {
            let counts = histogram::counts(sessions_secs);
            histogram::hit_test(w, h, &counts, x, y)
        }
        _ => None,
    }
}

/// Render the dashboard charts for the current app state.
pub fn render_all(app: &App) {
    let derived = app.derived();
    let theme = Theme::new(*app.dark.borrow());
    let filter = *app.key_filter.borrow();
    let focused = app.focused.borrow().clone();
    let hover_key = *app.hover_key.borrow();
    let calendar_window = app.calendar_window(&derived.daily);

    for (id, _el, canvas) in &app.canvases {
        canvas.clear();
        draw_chart(
            id,
            canvas,
            &derived.stats,
            &derived.monthly,
            &derived.daily,
            &derived.sessions_secs,
            calendar_window,
            &theme,
            filter,
            &focused,
            hover_key,
        );
    }
}

/// Redraw a single chart card (used to update the per-key cumulative
/// highlight without re-rendering the whole dashboard).
pub fn render_one(app: &App, id: &str) {
    let derived = app.derived();
    let theme = Theme::new(*app.dark.borrow());
    let filter = *app.key_filter.borrow();
    let focused = app.focused.borrow().clone();
    let hover_key = *app.hover_key.borrow();
    let calendar_window = app.calendar_window(&derived.daily);

    for (cid, _el, canvas) in &app.canvases {
        if cid != id {
            continue;
        }
        canvas.clear();
        draw_chart(
            cid,
            canvas,
            &derived.stats,
            &derived.monthly,
            &derived.daily,
            &derived.sessions_secs,
            calendar_window,
            &theme,
            filter,
            &focused,
            hover_key,
        );
        break;
    }
}

/// Nearest key index under `(x, y)` for the per-key cumulative chart, for the
/// hover highlight. Chooses the day series when the card is focused (tab
/// overlay) and the week series otherwise, mirroring `hit_test`.
pub fn keycumulative_hover_key(
    focused: &str,
    stats: &RangeStats,
    w: f64,
    h: f64,
    x: f64,
    y: f64,
) -> Option<usize> {
    let series = if focused == "keyCumulativeChart" {
        &stats.key_days_minutes
    } else {
        &stats.key_weeks_minutes
    };
    keycumulative::hit_key(w, h, series, x, y)
}

#[allow(clippy::too_many_arguments)]
fn draw_chart(
    id: &str,
    canvas: &dyn Canvas,
    stats: &RangeStats,
    monthly: &[(String, f64)],
    daily: &[(String, f64)],
    sessions_secs: &[u32],
    calendar_window: Option<calendar::Window>,
    theme: &Theme,
    filter: Option<u8>,
    focused: &str,
    hover_key: Option<usize>,
) {
    match id {
        "timeOfDayChart" => polar::polar(canvas, &stats.time_of_day, theme),
        "dayOfWeekChart" => {
            let labels: Vec<String> = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"]
                .iter()
                .map(|s| s.to_string())
                .collect();
            bars::vertical(canvas, &labels, &stats.day_of_week, "#10b981", theme);
        }
        "calendarChart" => {
            calendar::calendar(canvas, daily, filter.is_some(), theme, calendar_window)
        }
        "punchcardChart" => punchcard::punchcard(canvas, &stats.punchcard, theme),
        "topNotesChart" => hbars::hbars(canvas, &stats.top_notes, theme),
        "keyTrendChart" => keygrid::keygrid(canvas, &stats.key_weeks, filter, theme),
        "weeklyChart" => line::weekly(canvas, &stats.weekly, theme),
        "monthlyChart" => {
            let labels: Vec<String> = monthly.iter().map(|(m, _)| m.clone()).collect();
            let values: Vec<f64> = monthly.iter().map(|(_, v)| *v).collect();
            bars::vertical(canvas, &labels, &values, "#8b5cf6", theme);
        }
        "cumulativeChart" => {
            if focused == "cumulativeChart" {
                cumulative::cumulative(canvas, &stats.daily, &stats.daily_notes, theme);
            } else {
                cumulative::cumulative(canvas, &stats.weekly, &stats.weekly_notes, theme);
            }
        }
        "keyCumulativeChart" => {
            let series = if focused == "keyCumulativeChart" {
                &stats.key_days_minutes
            } else {
                &stats.key_weeks_minutes
            };
            keycumulative::keycumulative(canvas, series, theme, hover_key);
        }
        "histogramChart" => {
            let counts = histogram::counts(sessions_secs);
            histogram::histogram(canvas, &counts, theme);
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    struct RecordingCanvas {
        texts: RefCell<Vec<(String, f64, f64)>>,
    }

    impl RecordingCanvas {
        fn new() -> Self {
            Self {
                texts: RefCell::new(Vec::new()),
            }
        }
    }

    impl Canvas for RecordingCanvas {
        fn size(&self) -> (f64, f64) {
            (300.0, 200.0)
        }
        fn clear(&self) {}
        fn fill_rect(&self, _x: f64, _y: f64, _w: f64, _h: f64, _color: &str) {}
        fn rounded_rect(&self, _x: f64, _y: f64, _w: f64, _h: f64, _r: f64, _color: &str) {}
        fn line(
            &self,
            _x1: f64,
            _y1: f64,
            _x2: f64,
            _y2: f64,
            _color: &str,
            _width: f64,
            _dash: Option<&[f64]>,
        ) {
        }
        fn circle(&self, _cx: f64, _cy: f64, _r: f64, _color: &str, _fill: bool) {}
        fn polygon(&self, _points: &[(f64, f64)], _color: &str) {}
        fn sector(
            &self,
            _cx: f64,
            _cy: f64,
            _r_in: f64,
            _r_out: f64,
            _start: f64,
            _end: f64,
            _color: &str,
        ) {
        }
        fn arc(
            &self,
            _cx: f64,
            _cy: f64,
            _r: f64,
            _start: f64,
            _end: f64,
            _color: &str,
            _width: f64,
        ) {
        }
        fn text(&self, s: &str, x: f64, y: f64, _color: &str, _size: f64, _align: &str) {
            self.texts.borrow_mut().push((s.to_string(), x, y));
        }
    }

    #[test]
    fn formats_durations_with_carry() {
        assert_eq!(fmt_time(0.0), "0m");
        assert_eq!(fmt_time(0.5), "30s");
        assert_eq!(fmt_time(59.6), "1h");
        assert_eq!(fmt_time(119.99), "2h");
        assert_eq!(fmt_time(90.4), "1h 30m");
        assert_eq!(fmt_time(59.4), "59m");
    }

    #[test]
    fn formats_counts_and_steps() {
        assert_eq!(fmt_count(0), "0");
        assert_eq!(fmt_count(999), "999");
        assert_eq!(fmt_count(1000), "1,000");
        assert_eq!(fmt_count(1234567), "1,234,567");
        assert_eq!(nice_step(0.0, 5), 1.0);
        assert_eq!(nice_step(100.0, 5), 20.0);
        assert_eq!(short_date("2026-04-02"), "04-02");
    }

    #[test]
    fn zero_max_grid_has_finite_coordinates() {
        let canvas = RecordingCanvas::new();
        let theme = Theme::new(false);
        let step = draw_grid(&canvas, (50.0, 20.0, 200.0, 100.0), 0.0, 5, &theme);
        assert_eq!(step, 1.0);
        let texts = canvas.texts.borrow();
        assert_eq!(texts.len(), 1);
        assert_eq!(texts[0].0, "0m");
        assert!(texts[0].1.is_finite() && texts[0].2.is_finite());
    }
}
