use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlCanvasElement, HtmlElement, MouseEvent, Window};

mod canvas;
mod charts;
mod color;
mod data;
mod insights;

use canvas::{Canvas, WasmCanvas};
use data::{Dataset, RangeStats};
use tracker_core::{note_index, MIDI_MAX, MIDI_MIN, NUM_KEYS};

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

const CHART_IDS: [&str; 11] = [
    "timeOfDayChart",
    "dayOfWeekChart",
    "calendarChart",
    "punchcardChart",
    "keyTrendChart",
    "topNotesChart",
    "weeklyChart",
    "monthlyChart",
    "histogramChart",
    "cumulativeChart",
    "keyCumulativeChart",
];

struct App {
    dataset: RefCell<Dataset>,
    derived: RefCell<Option<Rc<Derived>>>,
    canvases: Vec<(String, HtmlCanvasElement, WasmCanvas)>,
    mode: RefCell<String>,
    dark: RefCell<bool>,
    key_filter: RefCell<Option<u8>>,
    focused: RefCell<String>,
    hover_key: RefCell<Option<usize>>,
    calendar_year: RefCell<Option<i32>>,
    tooltip: HtmlElement,
}

/// Aggregated chart series cached for the current range/key filter. Hover
/// handling and single-chart redraws reuse this instead of recomputing every
/// series over the whole dataset.
struct Derived {
    stats: RangeStats,
    daily: Vec<(String, f64)>,
    monthly: Vec<(String, f64)>,
    sessions_secs: Vec<u32>,
}

impl App {
    fn derived(&self) -> Rc<Derived> {
        if let Some(derived) = self.derived.borrow().as_ref() {
            return Rc::clone(derived);
        }
        let derived = {
            let ds = self.dataset.borrow();
            Rc::new(Derived {
                stats: ds.range_stats(),
                daily: ds.calendar_minutes(),
                monthly: ds.monthly(),
                sessions_secs: ds.sessions_secs_for_key(),
            })
        };
        *self.derived.borrow_mut() = Some(Rc::clone(&derived));
        derived
    }

    fn invalidate_derived(&self) {
        *self.derived.borrow_mut() = None;
    }

    /// Clear the per-key cumulative hover index without redrawing; the caller
    /// is about to re-render the charts anyway.
    fn reset_key_hover(&self) {
        *self.hover_key.borrow_mut() = None;
    }

    /// The calendar window for the currently selected view (a specific year or
    /// the latest 365 days).
    fn calendar_window(&self, days: &[(String, f64)]) -> Option<charts::calendar::Window> {
        match *self.calendar_year.borrow() {
            Some(year) => charts::calendar::Window::year(year),
            None => charts::calendar::Window::latest(days),
        }
    }
}

/// Initialize the dashboard: parse the embedded dataset and set up all canvas
/// backings (HiDPI-aware). Must be called once after the DOM is ready.
#[wasm_bindgen]
pub fn init(data_json: &str) -> Result<(), JsValue> {
    let dataset = Dataset::from_json(data_json).map_err(|e| JsValue::from_str(&e))?;

    let window: Window = web_sys::window().ok_or_else(|| JsValue::from_str("no window"))?;
    let document = window
        .document()
        .ok_or_else(|| JsValue::from_str("no document"))?;
    let dpr = window.device_pixel_ratio();

    let mut canvases = Vec::with_capacity(CHART_IDS.len());
    for id in CHART_IDS {
        let element = document
            .get_element_by_id(id)
            .ok_or_else(|| JsValue::from_str(&format!("canvas #{id} not found")))?;
        let canvas: HtmlCanvasElement = element
            .dyn_into()
            .map_err(|_| JsValue::from_str(&format!("#{id} is not a canvas")))?;
        let css_w = canvas.client_width() as f64;
        let css_h = canvas.client_height() as f64;
        canvas.set_width(((css_w * dpr).round()) as u32);
        canvas.set_height(((css_h * dpr).round()) as u32);
        let ctx = WasmCanvas::new(&canvas, dpr, css_w.max(1.0), css_h.max(1.0))?;
        canvases.push((id.to_string(), canvas, ctx));
    }

    let tooltip = document
        .get_element_by_id("tooltip")
        .ok_or_else(|| JsValue::from_str("no #tooltip element"))?
        .dyn_into::<HtmlElement>()
        .map_err(|_| JsValue::from_str("#tooltip is not an element"))?;

    let app = Rc::new(App {
        dataset: RefCell::new(dataset),
        derived: RefCell::new(None),
        canvases,
        mode: RefCell::new("hits".to_string()),
        dark: RefCell::new(false),
        key_filter: RefCell::new(None),
        focused: RefCell::new(String::new()),
        hover_key: RefCell::new(None),
        calendar_year: RefCell::new(None),
        tooltip,
    });

    // Re-render on window resize (devicePixelRatio may change too).
    let app_resize = Rc::clone(&app);
    let resize_cb = Closure::<dyn FnMut(web_sys::Event)>::wrap(Box::new(move |_| {
        resize_app(&app_resize);
    }));
    window.set_onresize(Some(resize_cb.as_ref().unchecked_ref()));
    resize_cb.forget();

    // Canvas hover tooltips.
    let app_hover = Rc::clone(&app);
    let move_cb = Closure::<dyn FnMut(MouseEvent)>::wrap(Box::new(move |ev: MouseEvent| {
        hover(&app_hover, &ev);
    }));
    document.set_onmousemove(Some(move_cb.as_ref().unchecked_ref()));
    move_cb.forget();

    APP.with(|slot| *slot.borrow_mut() = Some(app));

    // Initial full render over all records.
    set_range("1970-01-01", "9999-12-31");
    Ok(())
}

fn resize_app(app: &App) {
    let window = web_sys::window().unwrap();
    let dpr = window.device_pixel_ratio();
    for (_id, canvas, ctx) in &app.canvases {
        let css_w = canvas.client_width() as f64;
        let css_h = canvas.client_height() as f64;
        if css_w < 1.0 || css_h < 1.0 {
            continue;
        }
        canvas.set_width(((css_w * dpr).round()) as u32);
        canvas.set_height(((css_h * dpr).round()) as u32);
        ctx.reset(css_w, css_h, dpr);
    }
    charts::render_all(app);
    render_piano(app);
}

/// Re-measure every canvas (HiDPI-aware) and redraw. Called by JS on window
/// resize and when a chart card is expanded to fill the tab or collapsed.
#[wasm_bindgen]
pub fn resize() {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            resize_app(app);
        }
    });
}

/// Set which chart card is currently expanded to fill the tab (canvas id, or
/// `""` for none). The cumulative charts render at day granularity while
/// focused and weekly otherwise, so the expanded view shows finer detail.
#[wasm_bindgen]
pub fn set_focus(id: &str) {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.focused.borrow_mut() = id.to_string();
        }
    });
}

/// Show a tooltip over a chart, or hide it when hovering empty space. The
/// piano keyboard is handled by the JS tooltip handlers, so we leave it alone.
fn hover(app: &App, ev: &MouseEvent) {
    let Some(target) = ev.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
        clear_key_hover(app);
        app.tooltip.style().set_property("display", "none").ok();
        return;
    };
    if target.closest(".piano").ok().flatten().is_some() {
        clear_key_hover(app);
        return;
    }
    let id = target.id();
    if !CHART_IDS.contains(&id.as_str()) {
        clear_key_hover(app);
        app.tooltip.style().set_property("display", "none").ok();
        return;
    }
    let (x, y, w, h) = {
        let Some(canvas) = target.dyn_into::<HtmlCanvasElement>().ok() else {
            return;
        };
        let rect = canvas.get_bounding_client_rect();
        (
            ev.client_x() as f64 - rect.left(),
            ev.client_y() as f64 - rect.top(),
            canvas.client_width() as f64,
            canvas.client_height() as f64,
        )
    };
    let derived = app.derived();
    let focused = app.focused.borrow().clone();
    let Some(text) = charts::hit_test(
        &id,
        &focused,
        w,
        h,
        &derived.stats,
        &derived.daily,
        &derived.monthly,
        &derived.sessions_secs,
        app.calendar_window(&derived.daily),
        x,
        y,
    ) else {
        clear_key_hover(app);
        app.tooltip.style().set_property("display", "none").ok();
        return;
    };
    if id == "keyCumulativeChart" {
        let k = charts::keycumulative_hover_key(&focused, &derived.stats, w, h, x, y);
        if k != *app.hover_key.borrow() {
            *app.hover_key.borrow_mut() = k;
            charts::render_one(app, "keyCumulativeChart");
        }
    } else if app.hover_key.borrow().is_some() {
        clear_key_hover(app);
    }
    app.tooltip.set_text_content(Some(&text));
    app.tooltip.style().set_property("display", "block").ok();

    // Place the tooltip above the cursor (flipping below it near the top edge)
    // so it never covers the cell being highlighted.
    let gap = 10.0;
    let margin = 4.0;
    let rect = app.tooltip.get_bounding_client_rect();
    let mut left = ev.client_x() as f64 + 14.0;
    if left + rect.width() > viewport_width() - margin {
        left = ev.client_x() as f64 - rect.width() - 14.0;
    }
    let mut top = ev.client_y() as f64 - rect.height() - gap;
    if top < margin {
        top = ev.client_y() as f64 + 14.0;
    }
    app.tooltip
        .style()
        .set_property("left", &format!("{}px", left))
        .ok();
    app.tooltip
        .style()
        .set_property("top", &format!("{}px", top))
        .ok();
}

/// Drop the per-key cumulative hover highlight (and redraw that chart) if one
/// is active. Called whenever the cursor leaves the chart or the state that
/// feeds it changes.
fn clear_key_hover(app: &App) {
    if app.hover_key.borrow_mut().take().is_some() {
        charts::render_one(app, "keyCumulativeChart");
    }
}

fn viewport_width() -> f64 {
    web_sys::window()
        .and_then(|w| w.inner_width().ok())
        .and_then(|v| v.as_f64())
        .unwrap_or(1280.0)
}

/// Filter the dataset to `[start_iso, end_iso]` (inclusive) and redraw every
/// chart + the piano. Called by the JS glue on timeframe/date changes.
#[wasm_bindgen]
pub fn set_range(start_iso: &str, end_iso: &str) {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            app.dataset
                .borrow_mut()
                .set_range(start_iso.to_string(), end_iso.to_string());
            app.invalidate_derived();
            app.reset_key_hover();
            charts::render_all(app);
            render_piano(app);
            app.tooltip.style().set_property("display", "none").ok();
        }
    });
}

/// Toggle the piano heatmap mode ("hits" | "velocity") and re-color the keys.
#[wasm_bindgen]
pub fn set_piano_mode(mode: &str) {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.mode.borrow_mut() = mode.to_string();
            render_piano(app);
        }
    });
}

/// The active piano heatmap mode ("hits" | "velocity").
#[wasm_bindgen]
pub fn current_piano_mode() -> String {
    let mut out = "hits".to_string();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            out = app.mode.borrow().clone();
        }
    });
    out
}

/// Cross-filter every chart to a single MIDI key. Days that never played that
/// key stay empty in the calendar (re-scaled); the key is highlighted on the
/// piano and the key×week grid, and all derived series are re-scaled.
#[wasm_bindgen]
pub fn set_key_filter(midi: u8) {
    if note_index(midi).is_none() {
        return; // outside the 88-key range
    }
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.key_filter.borrow_mut() = Some(midi);
            app.dataset.borrow_mut().set_key_filter(midi);
            app.invalidate_derived();
            app.reset_key_hover();
            charts::render_all(app);
            render_piano(app);
            app.tooltip.style().set_property("display", "none").ok();
        }
    });
}

/// Like [`set_key_filter`] but by note name, e.g. `"C4"` or `"F#3"`.
#[wasm_bindgen]
pub fn set_key_filter_name(name: &str) {
    if let Some(midi) = midi_from_name(name) {
        set_key_filter(midi);
    }
}

/// The currently filtered key's note name, or `""` when no filter is active.
#[wasm_bindgen]
pub fn current_key() -> String {
    let mut out = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            if let Some(midi) = *app.key_filter.borrow() {
                out = tracker_core::note_name(midi);
            }
        }
    });
    out
}

/// Remove any active key filter.
#[wasm_bindgen]
pub fn clear_filter() {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.key_filter.borrow_mut() = None;
            app.dataset.borrow_mut().clear_key_filter();
            app.invalidate_derived();
            app.reset_key_hover();
            charts::render_all(app);
            render_piano(app);
            app.tooltip.style().set_property("display", "none").ok();
        }
    });
}

/// Map a scientific pitch name (`C4`, `F#3`, …) to a MIDI note number.
fn midi_from_name(name: &str) -> Option<u8> {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let name = name.trim();
    let mut chars = name.chars();
    let oct = chars.next_back()?;
    let letter = chars.as_str();
    if letter.is_empty() || !oct.is_ascii_digit() {
        return None;
    }
    let octave = oct.to_digit(10)? as i32;
    let n = NAMES.iter().position(|&x| x.eq_ignore_ascii_case(letter))? as i32;
    let midi = 12 * (octave + 1) + n;
    (MIDI_MIN as i32..=MIDI_MAX as i32)
        .contains(&midi)
        .then_some(midi as u8)
}

/// Headline hero data for the current range: practice seconds, the previous
/// equal-length period (for a delta), and the last 12 weekly totals (for the
/// sparkline). JSON: `{practice_time, prev_time, weekly}` where `weekly` is
/// `[[weekStartISO, minutes], …]` newest-first. All values are key-filtered.
#[wasm_bindgen]
pub fn hero() -> String {
    let mut out = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let ds = app.dataset.borrow();
            let practice_time: u64 = ds
                .filtered()
                .map(|r| (r.secs as f64 * ds.share(r)) as u64)
                .sum();

            let prev_time = previous_period_time(&ds);

            let weekly = ds.weekly_points(12);
            let json = serde_json::json!({
                "practice_time": practice_time,
                "prev_time": prev_time,
                "weekly": weekly,
            });
            out = json.to_string();
        }
    });
    out
}

/// Practice seconds in the equal-length period immediately before the range.
fn previous_period_time(ds: &Dataset) -> Option<u64> {
    use chrono::NaiveDate;
    let (start, end) = ds.range();
    let start = NaiveDate::parse_from_str(start, "%Y-%m-%d").ok()?;
    let end = NaiveDate::parse_from_str(end, "%Y-%m-%d").ok()?;
    if start <= NaiveDate::from_ymd_opt(1970, 1, 1)? {
        return None;
    }
    let span = end - start;
    let ps = start - span - chrono::Duration::days(1);
    let pe = start - chrono::Duration::days(1);
    Some(
        ds.all()
            .filter(|r| {
                NaiveDate::parse_from_str(&r.d, "%Y-%m-%d")
                    .map(|d| d >= ps && d <= pe)
                    .unwrap_or(false)
            })
            .map(|r| (r.secs as f64 * ds.share(r)) as u64)
            .sum(),
    )
}

/// Switch the calendar view to a full calendar year (e.g. `"2026"`), or pass
/// an empty string to return to the latest 365-day window.
#[wasm_bindgen]
pub fn set_calendar_year(year: &str) {
    let parsed = year
        .trim()
        .parse::<i32>()
        .ok()
        .filter(|y| charts::calendar::Window::year(*y).is_some());
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.calendar_year.borrow_mut() = parsed;
            app.tooltip.style().set_property("display", "none").ok();
            charts::render_one(app, "calendarChart");
        }
    });
}

/// Actionable insight cards for the current range and key filter, as JSON:
/// `[{"title":"Best day","text":"..."}, …]`.
#[wasm_bindgen]
pub fn insights() -> String {
    let mut out = "[]".to_string();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let derived = app.derived();
            let items = insights::build(
                &derived.stats,
                &derived.sessions_secs,
                *app.key_filter.borrow(),
                today_local(),
            );
            out = serde_json::to_string(&items).unwrap_or_else(|_| "[]".to_string());
        }
    });
    out
}

/// Switch chart chrome (axis text, grid lines, empty cells) between the light
/// and dark themes and re-render everything.
#[wasm_bindgen]
pub fn set_theme(dark: bool) {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.dark.borrow_mut() = dark;
            app.reset_key_hover();
            charts::render_all(app);
            render_piano(app);
            app.tooltip.style().set_property("display", "none").ok();
        }
    });
}

/// ISO date under `(x, y)` in the calendar chart, or empty string. Used by the
/// JS click handler to jump to that day.
#[wasm_bindgen]
pub fn calendar_date_at(x: f64, y: f64) -> String {
    let mut result = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let derived = app.derived();
            let Some(window) = app.calendar_window(&derived.daily) else {
                return;
            };
            for (id, _canvas, ctx) in &app.canvases {
                if id == "calendarChart" {
                    let (w, h) = ctx.size();
                    if let Some(d) = charts::calendar::date_at(w, h, window, x, y) {
                        result = d;
                    }
                    break;
                }
            }
        }
    });
    result
}

/// Pixel rect (x, y, w, h) + ISO date of the calendar cell under `(x, y)`, or
/// empty string outside any cell. JSON: `{"x":..,"y":..,"w":..,"h":..,"d":"iso"}`.
/// Drives the JS hover/drag highlight overlay on the GitHub-style grid.
#[wasm_bindgen]
pub fn calendar_cell_rect(x: f64, y: f64) -> String {
    let mut result = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let derived = app.derived();
            let Some(window) = app.calendar_window(&derived.daily) else {
                return;
            };
            for (id, _canvas, ctx) in &app.canvases {
                if id == "calendarChart" {
                    let (w, h) = ctx.size();
                    if let Some((cx, cy, cw, ch, d)) =
                        charts::calendar::cell_rect(w, h, window, x, y)
                    {
                        result = serde_json::json!({
                            "x": cx, "y": cy, "w": cw, "h": ch, "d": d
                        })
                        .to_string();
                    }
                    break;
                }
            }
        }
    });
    result
}

/// JSON array of every visible calendar cell: `[{"d":"iso","x":..,"y":..,
/// "w":..,"h":..}, …]` in column-major order. Drives the JS drag-to-select
/// highlight, which paints exactly the cells whose dates fall in the range.
#[wasm_bindgen]
pub fn calendar_cells() -> String {
    let mut result = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let derived = app.derived();
            let window = app.calendar_window(&derived.daily);
            for (id, _canvas, ctx) in &app.canvases {
                if id == "calendarChart" {
                    let (w, h) = ctx.size();
                    let cells = window
                        .map(|window| charts::calendar::cells(w, h, window))
                        .unwrap_or_default();
                    let cells_json: Vec<_> = cells
                        .iter()
                        .map(|(d, x, y, cw, ch)| {
                            serde_json::json!({ "d": d, "x": x, "y": y, "w": cw, "h": ch })
                        })
                        .collect();
                    result = serde_json::to_string(&cells_json).unwrap_or_default();
                    break;
                }
            }
        }
    });
    result
}

/// ISO week-start string under the x position `x` in the weekly chart, or
/// empty string. Used by the JS brush handler to select a week range.
#[wasm_bindgen]
pub fn weekly_date_at(x: f64, _y: f64) -> String {
    let mut result = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let derived = app.derived();
            for (id, _canvas, ctx) in &app.canvases {
                if id == "weeklyChart" {
                    let (w, h) = ctx.size();
                    if let Some(d) = charts::line::week_at(w, h, &derived.stats.weekly, x) {
                        result = d;
                    }
                    break;
                }
            }
        }
    });
    result
}

/// JSON object of the headline metrics for the current range, e.g.
/// `{"practice_time":123,"sessions":2,"active_days":1,"max_session":60,
/// "total_notes":50,"avg_session":61,"keys_per_min":24.4,
/// "streak_now":1,"streak_best":3}`.
#[wasm_bindgen]
pub fn metrics() -> String {
    let mut out = String::new();
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            let ds = app.dataset.borrow();
            let records: Vec<&tracker_core::DayRecordJson> = ds.filtered().collect();

            let mut practice_time = 0u64;
            let mut sessions = 0u64;
            let mut active_days = 0u64;
            let mut max_session = 0u32;
            let mut total_notes = 0u64;
            for r in &records {
                let share = ds.share(r);
                if share > 0.0 {
                    active_days += 1;
                    max_session = max_session.max(r.max);
                }
                practice_time += (r.secs as f64 * share) as u64;
                sessions += (r.sessions as f64 * share).round() as u64;
                total_notes += (r.notes as f64 * share).round() as u64;
            }

            let avg_session = if sessions > 0 {
                (practice_time as f64 / sessions as f64).round() as u64
            } else {
                0
            };
            let keys_per_min = if practice_time > 0 {
                total_notes as f64 / (practice_time as f64 / 60.0)
            } else {
                0.0
            };

            let dates: Vec<chrono::NaiveDate> = records
                .iter()
                .filter(|r| ds.share(r) > 0.0)
                .filter_map(|r| chrono::NaiveDate::parse_from_str(&r.d, "%Y-%m-%d").ok())
                .collect();
            let (streak_now, streak_best) = tracker_core::streak_over_dates(&dates, today_local());

            let m = serde_json::json!({
                "practice_time": practice_time,
                "sessions": sessions,
                "active_days": active_days,
                "max_session": max_session,
                "total_notes": total_notes,
                "avg_session": avg_session,
                "keys_per_min": (keys_per_min * 10.0).round() / 10.0,
                "streak_now": streak_now,
                "streak_best": streak_best,
            });
            out = m.to_string();
        }
    });
    out
}

/// The browser's local calendar date.
fn today_local() -> chrono::NaiveDate {
    let d = js_sys::Date::new_0();
    chrono::NaiveDate::from_ymd_opt(d.get_full_year() as i32, d.get_month() + 1, d.get_date())
        .unwrap_or_else(|| chrono::Local::now().date_naive())
}

/// Color the 88 DOM piano keys for the current range + mode.
fn render_piano(app: &App) {
    let document = web_sys::window().and_then(|w| w.document());
    let Some(document) = document else { return };

    let mut counts = [0u64; NUM_KEYS];
    let mut vel_sums = [0u64; NUM_KEYS];
    for r in app.dataset.borrow().filtered() {
        for (i, h) in r.hits.iter().enumerate() {
            counts[i] += *h as u64;
        }
        for (i, v) in r.vel.iter().enumerate() {
            vel_sums[i] += *v as u64;
        }
    }

    let mode = app.mode.borrow().clone();
    let total_count: u64 = counts.iter().sum();
    let max_count = counts.iter().copied().max().unwrap_or(1).max(1);
    let is_black = |midi: u8| matches!(midi % 12, 1 | 3 | 6 | 8 | 10);

    for midi in MIDI_MIN..=MIDI_MAX {
        let idx = (midi as usize) - (MIDI_MIN as usize);
        let Some(el) = document.get_element_by_id(&format!("key-{}", midi)) else {
            continue;
        };
        let Some(el) = el.dyn_into::<HtmlElement>().ok() else {
            continue;
        };

        let c = counts[idx];
        let avg_vel = if c > 0 {
            (vel_sums[idx] as f64 / c as f64).round() as u64
        } else {
            0
        };
        let pct = if total_count > 0 {
            c as f64 / total_count as f64 * 100.0
        } else {
            0.0
        };

        // Hover stats for the JS tooltip.
        el.set_attribute("data-hits", &charts::fmt_count(c)).ok();
        el.set_attribute("data-vel", &avg_vel.to_string()).ok();
        el.set_attribute("data-pct", &format!("{:.1}%", pct)).ok();

        // Share bar under the key: this key's share of all hits.
        let share = if total_count > 0 {
            (c as f64 / total_count as f64 * 100.0).min(100.0)
        } else {
            0.0
        };
        if let Some(bar) = document.get_element_by_id(&format!("keybar-{}", midi)) {
            let _ = bar.set_attribute("style", &format!("width: {:.1}%", share));
        }

        // Highlight the cross-filtered key.
        let filtered = *app.key_filter.borrow() == Some(midi);
        el.set_attribute("data-filtered", if filtered { "1" } else { "0" })
            .ok();

        let (value, _display) = if mode == "velocity" {
            (avg_vel as f64, String::new())
        } else {
            (c as f64, String::new())
        };

        let bg = if value <= 0.0 {
            if *app.dark.borrow() {
                if is_black(midi) {
                    "#111827".to_string()
                } else {
                    "#475569".to_string()
                }
            } else if is_black(midi) {
                "#000000".to_string()
            } else {
                "#ffffff".to_string()
            }
        } else if mode == "velocity" {
            color::velocity_color(value)
        } else {
            color::hits_color(value / max_count as f64, is_black(midi))
        };
        el.style().set_property("background-color", &bg).ok();
    }
}

#[cfg(test)]
mod tests {
    use super::midi_from_name;
    use tracker_core::note_name;

    #[test]
    fn parses_note_names() {
        assert_eq!(midi_from_name("C4"), Some(60));
        assert_eq!(midi_from_name("A0"), Some(21));
        assert_eq!(midi_from_name("C8"), Some(108));
        assert_eq!(midi_from_name("F#3"), Some(54));
        assert_eq!(midi_from_name(" c4 "), Some(60));
        assert_eq!(note_name(60), "C4");
    }

    #[test]
    fn rejects_invalid_note_names() {
        assert_eq!(midi_from_name(""), None);
        assert_eq!(midi_from_name("C"), None);
        assert_eq!(midi_from_name("H4"), None);
        assert_eq!(midi_from_name("C9"), None);
        assert_eq!(midi_from_name("G#9"), None);
        assert_eq!(midi_from_name("C-1"), None);
        assert_eq!(midi_from_name("4"), None);
        assert_eq!(midi_from_name("C4x"), None);
        assert_eq!(midi_from_name("é4"), None);
        assert_eq!(midi_from_name("C🎹"), None);
    }
}
