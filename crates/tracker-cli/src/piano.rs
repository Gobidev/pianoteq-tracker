/// Generate the 88-key piano keyboard DOM, one div per key.
///
/// Reproduces the original layout: 52 key-groups, each holding a white key and
/// (where applicable) a black key positioned at its right edge. White keys
/// carry a per-key share bar (`#keybar-<midi>`) whose width the wasm module
/// sets to that key's share of total hits. A row of octave-C labels sits below
/// the keyboard.
pub fn piano_html() -> String {
    const NOTE_NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];

    let mut html = String::from("<div class=\"piano-wrap\"><div class=\"piano\">\n");
    let mut note: i32 = 21;
    while note <= 108 {
        let n_mod = (note % 12) as usize;
        let name = format!("{}{}", NOTE_NAMES[n_mod], (note / 12) - 1);
        let has_black = matches!(n_mod, 0 | 2 | 5 | 7 | 9) && note < 108;

        html.push_str("  <div class=\"key-group\">\n");
        html.push_str(&format!(
            "    <div id=\"key-{}\" class=\"white-key\" data-note=\"{}\" data-hits=\"0\" role=\"button\" tabindex=\"0\" aria-label=\"{} key\"><div class=\"key-bar\" id=\"keybar-{}\"></div></div>\n",
            note, name, name, note
        ));

        if has_black {
            let black_note = note + 1;
            let black_mod = (black_note % 12) as usize;
            let black_name = format!("{}{}", NOTE_NAMES[black_mod], (black_note / 12) - 1);
            html.push_str(&format!(
                "    <div id=\"key-{}\" class=\"black-key\" data-note=\"{}\" data-hits=\"0\" role=\"button\" tabindex=\"0\" aria-label=\"{} key\"></div>\n",
                black_note, black_name, black_name
            ));
            note += 2;
        } else {
            note += 1;
        }
        html.push_str("  </div>\n");
    }
    html.push_str("</div>\n");

    // Octave labels: position each octave C at its white-key offset.
    let mut labels = String::from("<div class=\"piano-labels\">");
    for octave_c in (24..=108).step_by(12) {
        let name = format!("C{}", (octave_c / 12) - 1);
        let left = white_index(octave_c) as f64 / 52.0 * 100.0;
        labels.push_str(&format!(
            "<span class=\"octave-label\" style=\"left:{:.2}%\">{}</span>",
            left, name
        ));
    }
    labels.push_str("</div></div>");
    html.push_str(&labels);
    html
}

/// Number of white keys strictly below `midi` (keyboard starts at A0 = 21).
fn white_index(midi: i32) -> i32 {
    (21..midi)
        .filter(|&n| matches!(n % 12, 0 | 2 | 4 | 5 | 7 | 9 | 11))
        .count() as i32
}

#[cfg(test)]
mod tests {
    use super::piano_html;

    #[test]
    fn generates_88_keys_and_octave_labels() {
        let html = piano_html();
        assert_eq!(html.matches("<div class=\"key-group\">").count(), 52);
        for midi in 21..=108 {
            assert!(
                html.contains(&format!("id=\"key-{midi}\"")),
                "missing key {midi}"
            );
        }
        // 52 white keys and 36 black keys.
        assert_eq!(html.matches("white-key").count(), 52);
        assert_eq!(html.matches("black-key").count(), 36);
        for label in ["C1", "C4", "C8"] {
            assert!(
                html.contains(&format!(">{label}</span>")),
                "missing {label}"
            );
        }
        assert!(html.contains("aria-label=\"C4 key\""));
        assert!(html.contains("role=\"button\""));
    }
}
