//! Color scales shared across charts (kept in sync with the previous UI).

/// Practice-time intensity scale used by the 1-year calendar heatmap.
/// Buckets in minutes, matching the previous `practiceVisualMap`.
pub fn calendar_color(minutes: f64) -> &'static str {
    if minutes <= 0.0 {
        "#ebedf0"
    } else if minutes <= 15.0 {
        "#a7f3d0"
    } else if minutes <= 45.0 {
        "#34d399"
    } else if minutes <= 90.0 {
        "#10b981"
    } else {
        "#047857"
    }
}

/// Key-filtered variant: buckets relative to the strongest day so sparse
/// per-key minutes still fill the green ramp.
pub fn calendar_color_scaled(minutes: f64, max: f64) -> &'static str {
    if minutes <= 0.0 || max <= 0.0 {
        return "#ebedf0";
    }
    let t = (minutes / max).clamp(0.0, 1.0);
    if t < 0.25 {
        "#a7f3d0"
    } else if t < 0.5 {
        "#34d399"
    } else if t < 0.75 {
        "#10b981"
    } else {
        "#047857"
    }
}

/// Punchcard heatmap gradient (low -> high), matching the previous
/// `inRange` palette.
pub fn punchcard_color(t: f64) -> String {
    let palette = [
        "#f6faaa", "#FEE08B", "#FDAE61", "#F46D43", "#D53E4F", "#9E0142",
    ];
    let t = t.clamp(0.0, 1.0) * (palette.len() as f64 - 1.0);
    let i = t.floor() as usize;
    let j = (i + 1).min(palette.len() - 1);
    let f = t - i as f64;
    if f < 1e-9 {
        return palette[i].to_string();
    }
    lerp_hex(palette[i], palette[j], f)
}

/// Velocity red/green scale (0=green .. 127=red), matching the previous piano.
pub fn velocity_color(vel: f64) -> String {
    let t = (vel / 127.0).clamp(0.0, 1.0);
    if t < 0.5 {
        let s = t / 0.5;
        format!("rgb({}, 255, 0)", (255.0 * s).round() as i32)
    } else {
        let s = (t - 0.5) / 0.5;
        format!("rgb(255, {}, 0)", (255.0 * (1.0 - s)).round() as i32)
    }
}

/// Hits red intensity scale for the piano keyboard.
pub fn hits_color(t: f64, is_black: bool) -> String {
    if t <= 0.0 {
        return if is_black {
            "#000000".into()
        } else {
            "#ffffff".into()
        };
    }
    let v = t.sqrt();
    if is_black {
        format!("rgb({}, 0, 0)", (60.0 + 195.0 * v).round() as i32)
    } else {
        format!(
            "rgb(255, {}, {})",
            (255.0 * (1.0 - v)).round() as i32,
            (255.0 * (1.0 - v)).round() as i32
        )
    }
}

/// Key×time heatmap: translucent indigo with alpha proportional to intensity.
/// The alpha blend adapts to both light and dark card backgrounds.
pub fn key_heat_color(t: f64) -> String {
    let a = 0.14 + 0.86 * t.clamp(0.0, 1.0);
    format!("rgba(99, 102, 241, {:.3})", a)
}

fn lerp_hex(a: &str, b: &str, t: f64) -> String {
    let (ar, ag, ab) = hex_rgb(a);
    let (br, bg, bb) = hex_rgb(b);
    let mix = |x: u8, y: u8| (x as f64 + (y as f64 - x as f64) * t).round() as u8;
    format!("#{:02x}{:02x}{:02x}", mix(ar, br), mix(ag, bg), mix(ab, bb))
}

fn hex_rgb(s: &str) -> (u8, u8, u8) {
    let h = s.trim_start_matches('#');
    let channel = |i: usize| {
        h.get(i..i + 2)
            .and_then(|v| u8::from_str_radix(v, 16).ok())
            .unwrap_or(0)
    };
    (channel(0), channel(2), channel(4))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn calendar_scale_buckets() {
        assert_eq!(calendar_color(0.0), "#ebedf0");
        assert_eq!(calendar_color(15.0), "#a7f3d0");
        assert_eq!(calendar_color(45.0), "#34d399");
        assert_eq!(calendar_color(90.0), "#10b981");
        assert_eq!(calendar_color(90.1), "#047857");
        assert_eq!(calendar_color_scaled(0.0, 100.0), "#ebedf0");
        assert_eq!(calendar_color_scaled(100.0, 100.0), "#047857");
    }

    #[test]
    fn interpolates_palette_and_colors() {
        assert_eq!(punchcard_color(0.0), "#f6faaa");
        assert_eq!(punchcard_color(1.0), "#9E0142");
        assert_eq!(velocity_color(0.0), "rgb(0, 255, 0)");
        assert_eq!(velocity_color(127.0), "rgb(255, 0, 0)");
        assert_eq!(hits_color(0.0, true), "#000000");
        assert_eq!(hits_color(0.0, false), "#ffffff");
        assert!(hits_color(1.0, false).starts_with("rgb(255, 0, 0)"));
    }

    #[test]
    fn malformed_hex_does_not_panic() {
        assert_eq!(hex_rgb("#"), (0, 0, 0));
        assert_eq!(hex_rgb("#12"), (0x12, 0, 0));
        assert_eq!(hex_rgb("not-a-color"), (0, 0, 0));
        assert_eq!(hex_rgb("#aabbcc"), (0xaa, 0xbb, 0xcc));
    }
}
