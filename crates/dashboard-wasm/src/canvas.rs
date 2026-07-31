//! Thin canvas abstraction so chart drawing stays independent of `web-sys`
//! and can be unit-tested against a mock in the future.

use std::cell::Cell;

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, HtmlCanvasElement};

/// Minimal drawing surface used by the chart modules.
#[allow(clippy::too_many_arguments)]
pub trait Canvas {
    /// CSS-pixel dimensions of the drawing area.
    fn size(&self) -> (f64, f64);

    /// Wipe the canvas to transparent.
    fn clear(&self);

    /// Solid filled rectangle (used by calendar/punchcard heatmaps in M4).
    #[allow(dead_code)]
    fn fill_rect(&self, x: f64, y: f64, w: f64, h: f64, color: &str);

    /// Filled rectangle with rounded top corners (for bar charts).
    fn rounded_rect(&self, x: f64, y: f64, w: f64, h: f64, r: f64, color: &str);

    /// Stroked line segment (with optional dash pattern in CSS px).
    fn line(
        &self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: &str,
        width: f64,
        dash: Option<&[f64]>,
    );

    /// Filled (or stroked) circle.
    fn circle(&self, cx: f64, cy: f64, r: f64, color: &str, fill: bool);

    /// Filled polygon (used for line-chart area fills and donut sectors).
    fn polygon(&self, points: &[(f64, f64)], color: &str);

    /// Filled annular sector between `r_in` and `r_out`, from `start` to `end`
    /// radians (canvas convention: 0 = +x, positive = clockwise).
    fn sector(&self, cx: f64, cy: f64, r_in: f64, r_out: f64, start: f64, end: f64, color: &str);

    /// Stroked arc (used by the hand-split donut in M4).
    #[allow(dead_code)]
    fn arc(&self, cx: f64, cy: f64, r: f64, start: f64, end: f64, color: &str, width: f64);

    /// Text label at (x, y), horizontally aligned "left"/"center"/"right".
    fn text(&self, s: &str, x: f64, y: f64, color: &str, size: f64, align: &str);
}

/// `Canvas` backed by a `CanvasRenderingContext2d`, HiDPI-aware.
pub struct WasmCanvas {
    ctx: CanvasRenderingContext2d,
    css_w: Cell<f64>,
    css_h: Cell<f64>,
    dpr: Cell<f64>,
}

impl WasmCanvas {
    pub fn new(
        canvas: &HtmlCanvasElement,
        dpr: f64,
        css_w: f64,
        css_h: f64,
    ) -> Result<Self, JsValue> {
        let ctx = canvas
            .get_context("2d")?
            .ok_or_else(|| JsValue::from_str("no 2d context"))?
            .dyn_into::<CanvasRenderingContext2d>()
            .map_err(|_| JsValue::from_str("context is not 2d"))?;
        let this = WasmCanvas {
            ctx,
            css_w: Cell::new(css_w),
            css_h: Cell::new(css_h),
            dpr: Cell::new(dpr),
        };
        this.set_transform();
        Ok(this)
    }

    /// Called on resize after the backing store is resized.
    pub fn reset(&self, css_w: f64, css_h: f64, dpr: f64) {
        self.css_w.set(css_w);
        self.css_h.set(css_h);
        self.dpr.set(dpr);
        self.ctx.set_text_baseline("middle");
        self.set_transform();
    }

    fn set_transform(&self) {
        let d = self.dpr.get();
        self.ctx.set_transform(d, 0.0, 0.0, d, 0.0, 0.0).ok();
    }
}

impl Canvas for WasmCanvas {
    fn size(&self) -> (f64, f64) {
        (self.css_w.get(), self.css_h.get())
    }

    fn clear(&self) {
        let w = self.css_w.get() * self.dpr.get();
        let h = self.css_h.get() * self.dpr.get();
        self.ctx.save();
        self.ctx.set_transform(1.0, 0.0, 0.0, 1.0, 0.0, 0.0).ok();
        self.ctx.clear_rect(0.0, 0.0, w, h);
        self.ctx.restore();
    }

    fn fill_rect(&self, x: f64, y: f64, w: f64, h: f64, color: &str) {
        self.ctx.set_fill_style_str(color);
        self.ctx.fill_rect(x, y, w, h);
    }

    fn rounded_rect(&self, x: f64, y: f64, w: f64, h: f64, r: f64, color: &str) {
        let radius = r.min(w / 2.0).min(h / 2.0);
        self.ctx.set_fill_style_str(color);
        self.ctx.begin_path();
        self.ctx.move_to(x, y + h);
        self.ctx.line_to(x, y + radius);
        self.ctx
            .arc(
                x + radius,
                y + radius,
                radius,
                std::f64::consts::PI,
                std::f64::consts::PI * 1.5,
            )
            .ok();
        self.ctx.line_to(x + w - radius, y);
        self.ctx
            .arc(
                x + w - radius,
                y + radius,
                radius,
                std::f64::consts::PI * 1.5,
                std::f64::consts::PI * 2.0,
            )
            .ok();
        self.ctx.line_to(x + w, y + h);
        self.ctx.line_to(x, y + h);
        self.ctx.close_path();
        self.ctx.fill();
    }

    fn line(
        &self,
        x1: f64,
        y1: f64,
        x2: f64,
        y2: f64,
        color: &str,
        width: f64,
        dash: Option<&[f64]>,
    ) {
        self.ctx.set_stroke_style_str(color);
        self.ctx.set_line_width(width);
        if let Some(pattern) = dash {
            let arr = js_sys::Array::new();
            for d in pattern {
                arr.push(&JsValue::from_f64(*d));
            }
            let _ = self.ctx.set_line_dash(&arr);
        }
        self.ctx.begin_path();
        self.ctx.move_to(x1, y1);
        self.ctx.line_to(x2, y2);
        self.ctx.stroke();
        if dash.is_some() {
            let _ = self.ctx.set_line_dash(&js_sys::Array::new());
        }
    }

    fn circle(&self, cx: f64, cy: f64, r: f64, color: &str, fill: bool) {
        self.ctx.begin_path();
        self.ctx.arc(cx, cy, r, 0.0, std::f64::consts::TAU).ok();
        if fill {
            self.ctx.set_fill_style_str(color);
            self.ctx.fill();
        } else {
            self.ctx.set_stroke_style_str(color);
            self.ctx.stroke();
        }
    }

    fn polygon(&self, points: &[(f64, f64)], color: &str) {
        if points.is_empty() {
            return;
        }
        self.ctx.begin_path();
        self.ctx.move_to(points[0].0, points[0].1);
        for &(x, y) in &points[1..] {
            self.ctx.line_to(x, y);
        }
        self.ctx.close_path();
        self.ctx.set_fill_style_str(color);
        self.ctx.fill();
    }

    fn sector(&self, cx: f64, cy: f64, r_in: f64, r_out: f64, start: f64, end: f64, color: &str) {
        if r_out <= 0.0 {
            return;
        }
        self.ctx.begin_path();
        let _ = self.ctx.arc(cx, cy, r_out, start, end);
        let _ = self.ctx.arc(cx, cy, r_in, end, start);
        self.ctx.close_path();
        self.ctx.set_fill_style_str(color);
        self.ctx.fill();
    }

    fn arc(&self, cx: f64, cy: f64, r: f64, start: f64, end: f64, color: &str, width: f64) {
        self.ctx.set_stroke_style_str(color);
        self.ctx.set_line_width(width);
        self.ctx.begin_path();
        self.ctx.arc(cx, cy, r, start, end).ok();
        self.ctx.stroke();
    }

    fn text(&self, s: &str, x: f64, y: f64, color: &str, size: f64, align: &str) {
        self.ctx.set_fill_style_str(color);
        self.ctx
            .set_font(&format!("{}px system-ui, sans-serif", size));
        self.ctx.set_text_align(align);
        self.ctx.fill_text(s, x, y).ok();
        self.ctx.set_text_align("start");
    }
}
