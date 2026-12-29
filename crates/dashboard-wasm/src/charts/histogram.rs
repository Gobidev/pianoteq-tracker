//! Session-length distribution: a bar chart of how many sessions fall in each
//! duration bucket (0-5m, 5-10m, … 55-60m, then 1h+).

use crate::canvas::Canvas;
use crate::charts::{fmt_count, Theme};

/// Buckets: 0-5 … 55-60 minutes (12), plus a final "1h+" bucket.
pub const BUCKETS: usize = 13;

const MARGIN_LEFT: f64 = 44.0;
const MARGIN_RIGHT: f64 = 14.0;
const MARGIN_TOP: f64 = 14.0;
const MARGIN_BOTTOM: f64 = 32.0;

fn plot_area(w: f64, h: f64) -> (f64, f64, f64, f64) {
    (
        MARGIN_LEFT,
        MARGIN_TOP,
        (w - MARGIN_LEFT - MARGIN_RIGHT).max(1.0),
        (h - MARGIN_TOP - MARGIN_BOTTOM).max(1.0),
    )
}

/// Bucket index for a session duration in seconds.
pub fn bucket(secs: u32) -> usize {
    let m = secs.div_ceil(60) as usize;
    if m == 0 {
        0
    } else if m <= 60 {
        (m - 1) / 5
    } else {
        BUCKETS - 1
    }
}

fn label(i: usize) -> String {
    if i == BUCKETS - 1 {
        "1h+".into()
    } else {
        format!("{}m", (i + 1) * 5)
    }
}

/// Bucket counts from a slice of session durations.
pub fn counts(sessions_secs: &[u32]) -> [u64; BUCKETS] {
    let mut c = [0u64; BUCKETS];
    for s in sessions_secs {
        c[bucket(*s)] += 1;
    }
    c
}

/// Tooltip for the bar under `(x, y)`.
pub fn hit_test(w: f64, h: f64, counts: &[u64; BUCKETS], x: f64, y: f64) -> Option<String> {
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);
    if x < x0 || x > x0 + plot_w || y < y0 || y > y0 + plot_h {
        return None;
    }
    let slot = plot_w / BUCKETS as f64;
    let i = ((x - x0) / slot) as usize;
    if i >= BUCKETS {
        return None;
    }
    Some(format!("{} — {} sessions", label(i), fmt_count(counts[i])))
}

/// Draw the session-length histogram.
pub fn histogram(canvas: &dyn Canvas, counts: &[u64; BUCKETS], theme: &Theme) {
    let (w, h) = canvas.size();
    let (x0, y0, plot_w, plot_h) = plot_area(w, h);

    let max_value = counts.iter().copied().max().unwrap_or(0) as f64;
    if max_value <= 0.0 {
        canvas.text(
            "No sessions in this range",
            w / 2.0,
            h / 2.0,
            theme.muted,
            12.0,
            "center",
        );
        return;
    }

    let slot = plot_w / BUCKETS as f64;
    let bar_w = (slot * 0.66).clamp(2.0, 48.0);
    for (i, &c) in counts.iter().enumerate() {
        let bar_h = (c as f64 / max_value) * plot_h;
        if bar_h > 0.0 {
            canvas.rounded_rect(
                x0 + i as f64 * slot + (slot - bar_w) / 2.0,
                y0 + plot_h - bar_h,
                bar_w,
                bar_h,
                4.0,
                "#6366f1",
            );
        }
        if i % 2 == 0 || i == BUCKETS - 1 {
            canvas.text(
                &label(i),
                x0 + i as f64 * slot + slot / 2.0,
                y0 + plot_h + 10.0,
                theme.muted,
                9.0,
                "center",
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assigns_durations_to_buckets() {
        assert_eq!(bucket(0), 0);
        assert_eq!(bucket(1), 0);
        assert_eq!(bucket(300), 0);
        assert_eq!(bucket(301), 1);
        assert_eq!(bucket(3600), 11);
        assert_eq!(bucket(3601), BUCKETS - 1);
        assert_eq!(bucket(u32::MAX), BUCKETS - 1);
    }

    #[test]
    fn counts_sessions_per_bucket() {
        let counts = counts(&[0, 60, 299, 300, 301, 3599, 3600, 7200]);
        assert_eq!(counts[0], 4);
        assert_eq!(counts[1], 1);
        assert_eq!(counts[11], 2);
        assert_eq!(counts[12], 1);
        assert_eq!(counts.iter().sum::<u64>(), 8);
    }
}
