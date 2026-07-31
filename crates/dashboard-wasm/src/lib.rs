use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Element, HtmlCanvasElement, HtmlElement, MouseEvent, Window};

mod canvas;
mod charts;
mod color;
mod data;

use canvas::{Canvas, WasmCanvas};
use data::Dataset;
use tracker_core::{MIDI_MAX, MIDI_MIN, NUM_KEYS};

thread_local! {
    static APP: RefCell<Option<Rc<App>>> = const { RefCell::new(None) };
}

const CHART_IDS: [&str; 8] = [
    "timeOfDayChart",
    "dayOfWeekChart",
    "calendarChart",
    "punchcardChart",
    "keyTrendChart",
    "topNotesChart",
    "weeklyChart",
    "monthlyChart",
];

struct App {
    dataset: RefCell<Dataset>,
    canvases: Vec<(String, HtmlCanvasElement, WasmCanvas)>,
    mode: RefCell<String>,
    dark: RefCell<bool>,
    tooltip: HtmlElement,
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
        canvases,
        mode: RefCell::new("hits".to_string()),
        dark: RefCell::new(false),
        tooltip,
    });

    // Re-render on window resize (devicePixelRatio may change too).
    let app_resize = Rc::clone(&app);
    let resize_cb = Closure::<dyn FnMut(web_sys::Event)>::wrap(Box::new(move |_| {
        resize(&app_resize);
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

fn resize(app: &App) {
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

/// Show a tooltip over a chart, or hide it when hovering empty space. The
/// piano keyboard is handled by the JS tooltip handlers, so we leave it alone.
fn hover(app: &App, ev: &MouseEvent) {
    let Some(target) = ev.target().and_then(|t| t.dyn_into::<Element>().ok()) else {
        app.tooltip.style().set_property("display", "none").ok();
        return;
    };
    if target.closest(".piano").ok().flatten().is_some() {
        return;
    }
    let id = target.id();
    if !CHART_IDS.contains(&id.as_str()) {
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
    let stats = app.dataset.borrow().range_stats();
    let daily = app.dataset.borrow().daily_minutes();
    let monthly = app.dataset.borrow().monthly();
    let Some(text) = charts::hit_test(&id, w, h, &stats, &daily, &monthly, x, y) else {
        app.tooltip.style().set_property("display", "none").ok();
        return;
    };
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

/// Switch chart chrome (axis text, grid lines, empty cells) between the light
/// and dark themes and re-render everything.
#[wasm_bindgen]
pub fn set_theme(dark: bool) {
    APP.with(|slot| {
        if let Some(app) = slot.borrow().as_deref() {
            *app.dark.borrow_mut() = dark;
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
            let daily = app.dataset.borrow().daily_minutes();
            for (id, _canvas, ctx) in &app.canvases {
                if id == "calendarChart" {
                    let (w, h) = ctx.size();
                    if let Some(d) = charts::calendar::date_at(w, h, &daily, x, y) {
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
                practice_time += r.secs as u64;
                sessions += r.sessions as u64;
                active_days += 1;
                max_session = max_session.max(r.max);
                total_notes += r.notes as u64;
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
