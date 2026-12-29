use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use tracker_cli::{run, Args};

fn vlq(mut v: u32) -> Vec<u8> {
    let mut bytes = vec![(v as u8) & 0x7f];
    v >>= 7;
    while v > 0 {
        bytes.insert(0, ((v as u8) & 0x7f) | 0x80);
        v >>= 7;
    }
    bytes
}

/// Minimal type-0 SMF from `(delta, status, d1, d2)` events.
fn midi_file(events: &[(u32, u8, u8, u8)]) -> Vec<u8> {
    let mut track = Vec::new();
    for (delta, status, d1, d2) in events {
        track.extend(vlq(*delta));
        track.push(*status);
        track.push(*d1);
        track.push(*d2);
    }
    track.extend(vlq(0));
    track.extend_from_slice(&[0xff, 0x2f, 0x00]);

    let mut out = Vec::new();
    out.extend_from_slice(b"MThd");
    out.extend_from_slice(&[0, 0, 0, 6, 0, 0, 0, 1, 1, 0xe0]);
    out.extend_from_slice(b"MTrk");
    out.extend_from_slice(&(track.len() as u32).to_be_bytes());
    out.extend_from_slice(&track);
    out
}

fn note_on(note: u8, vel: u8) -> (u32, u8, u8, u8) {
    (0, 0x90, note, vel)
}

fn unique_dir(tag: &str) -> PathBuf {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let n = COUNTER.fetch_add(1, Ordering::SeqCst);
    std::env::temp_dir().join(format!(
        "pianoteq-test-{}-{}-{}",
        tag,
        std::process::id(),
        n
    ))
}

fn write_midi(dir: &Path, name: &str, events: &[(u32, u8, u8, u8)]) {
    let path = dir.join(name);
    std::fs::write(&path, midi_file(events)).unwrap();
}

#[test]
fn generates_html_from_fixture_tree() {
    let dir = unique_dir("gen");
    let input = dir.join("archive");
    let output = dir.join("dashboard").join("index.html");
    std::fs::create_dir_all(&input).unwrap();

    // Two sessions on 2026-04-02, one on 2026-04-03, plus a malformed file.
    write_midi(
        &input,
        "2026-04-02 1953 (Thursday) 3 notes, 60 seconds.mid",
        &[note_on(60, 100), note_on(60, 50), note_on(72, 127)],
    );
    write_midi(
        &input,
        "2026-04-02 2000 (Thursday) 1 notes, 30 seconds.mid",
        &[note_on(21, 1)],
    );
    write_midi(
        &input,
        "2026-04-03 0800 (Friday) 2 notes, 120 seconds.mid",
        &[note_on(60, 64), note_on(108, 127)],
    );
    write_midi(&input, "garbage.mid", &[note_on(60, 100)]);
    // Non-midi extension must be ignored.
    std::fs::write(input.join("readme.txt"), "not midi").unwrap();

    let args = Args {
        input,
        output: output.clone(),
        jobs: 2,
        verbose: 0,
        wasm_dir: dir.join("no-wasm-here"),
        watch: false,
        serve: None,
        cache_file: None,
        no_cache: true,
    };
    run(&args).unwrap();

    let html = std::fs::read_to_string(&output).unwrap();

    // Embedded data reflects the three parsed sessions.
    assert!(html.contains(r#""d":"2026-04-02""#));
    assert!(html.contains(r#""d":"2026-04-03""#));
    assert!(!html.contains(r#""d":"2026-04-01""#));

    // Per-session records are embedded too (3 sessions + their start times).
    assert!(html.contains(r#""start_secs":71580"#)); // 1953 -> 19*3600+53*60
    assert!(html.contains(r#""start_secs":7200"#)); // 2000
    assert!(html.contains(r#""start_secs":28800"#)); // 0800
    assert!(html.contains(r#""secs":60"#));
    assert!(html.contains(r#""secs":30"#));
    assert!(html.contains(r#""secs":120"#));
    assert!(html.contains(r#""notes":3"#));

    // Piano keyboard present (52 key-groups in the DOM).
    assert_eq!(html.matches(r#"<div class="key-group">"#).count(), 52);
    assert!(html.contains(r#"id="key-60""#));
    assert!(html.contains(r#"id="key-108""#));

    // All chart canvases present.
    for id in [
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
    ] {
        assert!(html.contains(&format!("id=\"{}\"", id)), "missing {id}");
    }

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn errors_when_no_midi_files() {
    let dir = unique_dir("empty");
    std::fs::create_dir_all(&dir).unwrap();
    let args = Args {
        input: dir.clone(),
        output: dir.join("index.html"),
        jobs: 1,
        verbose: 0,
        wasm_dir: dir.join("no-wasm-here"),
        watch: false,
        serve: None,
        cache_file: None,
        no_cache: true,
    };
    assert!(run(&args).is_err());
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn store_reconciles_incrementally() {
    use tracker_cli::store::FileStore;

    let dir = unique_dir("watch");
    let input = dir.join("archive");
    std::fs::create_dir_all(&input).unwrap();

    write_midi(
        &input,
        "2026-04-02 1000 (Thursday) 2 notes, 60 seconds.mid",
        &[note_on(60, 100), note_on(60, 50)],
    );
    write_midi(
        &input,
        "2026-04-03 1000 (Friday) 1 notes, 30 seconds.mid",
        &[note_on(72, 64)],
    );

    let mut store = FileStore::scan(&input, 2);
    assert_eq!(store.records().len(), 2);
    assert_eq!(store.parsed_count(), 2);

    // No changes -> nothing to re-parse.
    assert!(!store.reconcile(&input, 2).unwrap());
    assert_eq!(store.records().len(), 2);

    // A new file appears -> re-parsed, dataset grows.
    write_midi(
        &input,
        "2026-04-04 1000 (Saturday) 1 notes, 60 seconds.mid",
        &[note_on(60, 1)],
    );
    assert!(store.reconcile(&input, 2).unwrap());
    assert_eq!(store.records().len(), 3);

    // A file disappears -> entry dropped, dataset shrinks.
    std::fs::remove_file(input.join("2026-04-03 1000 (Friday) 1 notes, 30 seconds.mid")).unwrap();
    assert!(store.reconcile(&input, 2).unwrap());
    assert_eq!(store.records().len(), 2);

    // Stable again.
    assert!(!store.reconcile(&input, 2).unwrap());

    // A modified file (different length) is detected and re-parsed.
    write_midi(
        &input,
        "2026-04-04 1000 (Saturday) 1 notes, 60 seconds.mid",
        &[note_on(60, 1), note_on(60, 2), note_on(60, 3)],
    );
    assert!(store.reconcile(&input, 2).unwrap());
    assert_eq!(store.parsed_count(), 2);
    assert_eq!(
        store
            .records()
            .iter()
            .find(|r| r.date.to_string() == "2026-04-04")
            .unwrap()
            .notes,
        3
    );
    assert!(!store.reconcile(&input, 2).unwrap());

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn persistent_parse_cache_reuses_unchanged_files() {
    use tracker_cli::store::FileStore;

    let dir = unique_dir("cache");
    let input = dir.join("archive");
    let cache_file = dir.join("cache").join("parse-cache.json");
    std::fs::create_dir_all(&input).unwrap();

    let name = "2026-04-02 1000 (Thursday) 2 notes, 60 seconds.mid";
    let path = input.join(name);
    let original = midi_file(&[note_on(60, 100), note_on(60, 50)]);
    std::fs::write(&path, &original).unwrap();

    let first = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(first.parsed_count(), 1);
    assert_eq!(first.records().len(), 1);
    assert!(cache_file.exists());

    // Replace the body with same-length garbage while preserving mtime: the
    // cache entry still matches, so the parse result is reused without reading.
    let mtime = std::fs::metadata(&path).unwrap().modified().unwrap();
    std::fs::write(&path, vec![0u8; original.len()]).unwrap();
    let file = std::fs::OpenOptions::new().write(true).open(&path).unwrap();
    file.set_modified(mtime).unwrap();

    let second = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(second.parsed_count(), 1);
    assert_eq!(second.records()[0].notes, 2);

    // Without the cache the corrupted MIDI is not parsed.
    let uncached = FileStore::scan_with_cache(&input, 2, None);
    assert_eq!(uncached.parsed_count(), 0);

    // A corrupt cache file is ignored (and subsequently rewritten).
    std::fs::write(&cache_file, b"not json").unwrap();
    let recovered = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(recovered.records().len(), 0);
    let text = std::fs::read_to_string(&cache_file).unwrap();
    assert!(text.starts_with('{'));

    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn persistent_cache_prunes_removed_files_and_handles_version_mismatch() {
    use tracker_cli::store::FileStore;

    let dir = unique_dir("cache-prune");
    let input = dir.join("archive");
    let cache_file = dir.join("parse-cache.json");
    std::fs::create_dir_all(&input).unwrap();

    let keep = "2026-04-02 1000 (Thursday) 1 notes, 60 seconds.mid";
    let removed = "2026-04-03 1000 (Friday) 1 notes, 60 seconds.mid";
    write_midi(&input, keep, &[note_on(60, 100)]);
    write_midi(&input, removed, &[note_on(72, 100)]);

    let first = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(first.records().len(), 2);
    let cache: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cache_file).unwrap()).unwrap();
    assert_eq!(cache["entries"].as_object().unwrap().len(), 2);

    // Removing an archive file prunes its entry from the persistent cache.
    std::fs::remove_file(input.join(removed)).unwrap();
    let second = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(second.records().len(), 1);
    let cache: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cache_file).unwrap()).unwrap();
    assert_eq!(cache["entries"].as_object().unwrap().len(), 1);

    // An unsupported cache version is ignored, re-parsed, and rewritten.
    let mut stale = cache;
    stale["version"] = serde_json::json!(99);
    std::fs::write(&cache_file, serde_json::to_vec(&stale).unwrap()).unwrap();
    let third = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(third.records().len(), 1);
    let rewritten: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cache_file).unwrap()).unwrap();
    assert_eq!(rewritten["version"], 2);
    assert_eq!(rewritten["entries"].as_object().unwrap().len(), 1);

    // Removing all files prunes the cache to an empty entry map.
    std::fs::remove_file(input.join(keep)).unwrap();
    let empty = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(empty.records().len(), 0);
    let pruned: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cache_file).unwrap()).unwrap();
    assert_eq!(pruned["entries"].as_object().unwrap().len(), 0);

    std::fs::remove_dir_all(&dir).ok();
}

#[cfg(unix)]
#[test]
fn persistent_cache_skips_non_utf8_paths_without_failing() {
    use std::os::unix::ffi::OsStringExt;
    use tracker_cli::store::FileStore;

    let dir = unique_dir("cache-nonutf8");
    let input = dir.join("archive");
    let cache_file = dir.join("parse-cache.json");
    let weird = input.join(std::ffi::OsString::from_vec(vec![b'a', 0xff]));
    std::fs::create_dir_all(&weird).unwrap();
    write_midi(
        &weird,
        "2026-04-04 1000 (Saturday) 1 notes, 60 seconds.mid",
        &[note_on(60, 100)],
    );

    let first = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(first.parsed_count(), 1);
    assert!(cache_file.exists());
    let cache: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(&cache_file).unwrap()).unwrap();
    assert_eq!(cache["entries"].as_object().unwrap().len(), 0);

    let second = FileStore::scan_with_cache(&input, 2, Some(&cache_file));
    assert_eq!(second.parsed_count(), 1);

    std::fs::remove_dir_all(&dir).ok();
}
