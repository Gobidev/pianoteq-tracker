pub mod piano;
pub mod store;
pub mod watch;

use std::path::{Path, PathBuf};
use std::time::Instant;

use anyhow::{Context, Result};
use askama::Template;
use base64::Engine;
use clap::Parser;
use log::{info, warn};

use store::FileStore;
use tracker_core::{dashboard_data, DayRecord};

/// Directory (default) containing the wasm-bindgen build outputs, relative to
/// the workspace root. Override with `--wasm-dir` or `PIANOTEQ_WASM_DIR`.
const DEFAULT_WASM_DIR: &str = "crates/tracker-cli/wasm";

#[derive(Debug, Clone, Parser)]
#[command(
    name = "pianoteq_tracker",
    version,
    about = "Pianoteq practice tracker — generates a self-contained HTML dashboard from archived MIDI files."
)]
pub struct Args {
    /// Directory containing Pianoteq MIDI files (searched recursively).
    #[arg(short, long, default_value = ".")]
    pub input: PathBuf,

    /// Output HTML file path.
    #[arg(short, long, default_value = "index.html")]
    pub output: PathBuf,

    /// Number of parallel parse workers.
    #[arg(short = 'j', long, default_value_t = default_jobs())]
    pub jobs: usize,

    /// Increase logging verbosity (repeat for debug/trace).
    #[arg(short, long, action = clap::ArgAction::Count)]
    pub verbose: u8,

    /// Directory with wasm-bindgen outputs (`dashboard_wasm.js` +
    /// `dashboard_wasm_bg.wasm`) to inline into the page.
    #[arg(long, env = "PIANOTEQ_WASM_DIR", default_value = DEFAULT_WASM_DIR)]
    pub wasm_dir: PathBuf,

    /// Keep running: watch the input directory and regenerate the dashboard
    /// whenever MIDI files are added, changed, or removed.
    #[arg(long)]
    pub watch: bool,
}

fn default_jobs() -> usize {
    std::thread::available_parallelism()
        .map(|n| n.get())
        .unwrap_or(4)
}

/// Configure process-wide logging based on the verbosity level.
pub fn init_logging(verbose: u8) {
    let level = match verbose {
        0 => log::LevelFilter::Info,
        1 => log::LevelFilter::Debug,
        _ => log::LevelFilter::Trace,
    };
    env_logger::Builder::new()
        .filter_level(level)
        .format_timestamp_secs()
        .init();
}

/// Run the full dashboard pipeline: discover, parse, aggregate, render, write.
/// With `--watch`, keeps running and regenerates on archive changes.
pub fn run(args: &Args) -> Result<()> {
    let start = Instant::now();

    // The wasm glue + base64 are constant across regenerations — load once.
    let wasm = load_wasm(&args.wasm_dir);
    let mut store = FileStore::scan(&args.input, args.jobs);

    if store.is_empty() {
        if args.watch {
            warn!(
                "no .mid files found under '{}'; dashboard will be empty until new files appear",
                args.input.display()
            );
        } else {
            anyhow::bail!("no .mid files found under '{}'", args.input.display());
        }
    } else {
        info!(
            "Parsed {} sessions in {:.2}s",
            store.parsed_count(),
            start.elapsed().as_secs_f64()
        );
    }

    build_and_write(args, &store, &wasm)?;

    if args.watch {
        watch::watch(args, &mut store, &wasm)?;
    }
    Ok(())
}

/// Rebuild the dashboard HTML from the store and write it to `args.output`.
pub fn build_and_write(
    args: &Args,
    store: &FileStore,
    wasm: &Option<(String, String)>,
) -> Result<()> {
    let start = Instant::now();

    let records: Vec<DayRecord> = store.records();
    let data = dashboard_data(&records);
    let json = serde_json::to_string(&data).context("serialize dashboard data")?;
    let html = render_html(&json, &data.generated_at, wasm.clone());

    if let Some(parent) = args.output.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent).context("create output directory")?;
        }
    }
    std::fs::write(&args.output, &html)
        .with_context(|| format!("write {}", args.output.display()))?;

    let practice_hours = records.iter().map(|r| r.duration).sum::<u64>() as f64 / 3600.0;
    let total_notes: u64 = records.iter().map(|r| r.notes).sum();
    let first = records.first().map(|r| r.date);
    let last = records.last().map(|r| r.date);

    info!(
        "Wrote {} ({} days, {:.2} practice hours, {} notes, {:.1} KiB) in {:.2}s",
        args.output.display(),
        records.len(),
        practice_hours,
        total_notes,
        html.len() as f64 / 1024.0,
        start.elapsed().as_secs_f64()
    );
    info!(
        "Range: {:?} .. {:?}",
        first.map(|d| d.to_string()),
        last.map(|d| d.to_string())
    );
    Ok(())
}

#[derive(Template)]
#[template(path = "index.html")]
struct IndexTemplate {
    generated_at: String,
    data_json: String,
    piano_html: String,
    has_wasm: bool,
    wasm_glue: String,
    wasm_b64: String,
}

/// Load the wasm-bindgen web glue + wasm binary and prepare them for inlining.
/// Returns `None` (with a warning) if the build outputs are missing, so the
/// CLI can still emit a dashboard with placeholder charts.
fn load_wasm(dir: &Path) -> Option<(String, String)> {
    let js_path = dir.join("dashboard_wasm.js");
    let wasm_path = dir.join("dashboard_wasm_bg.wasm");
    let js = match std::fs::read_to_string(&js_path) {
        Ok(s) => s,
        Err(e) => {
            warn!(
                "WASM glue not found at {} ({}); charts will be blank. \
                 Build it with: cargo build --release --target wasm32-unknown-unknown -p dashboard-wasm \
                 && wasm-bindgen --target web --no-typescript --out-dir {} ...",
                js_path.display(),
                e,
                dir.display()
            );
            return None;
        }
    };
    let wasm = match std::fs::read(&wasm_path) {
        Ok(b) => b,
        Err(e) => {
            warn!(
                "WASM binary not found at {} ({}); charts will be blank.",
                wasm_path.display(),
                e
            );
            return None;
        }
    };

    // The glue is a module with `export function`s; rewrite to plain
    // declarations so it can live inside an inline `<script type="module">`,
    // then drop the trailing `export { ... };`.
    let glue = js.replace("export function ", "function ");
    let glue = glue
        .lines()
        .filter(|line| !line.trim_start().starts_with("export { initSync"))
        .collect::<Vec<_>>()
        .join("\n");

    let b64 = base64::engine::general_purpose::STANDARD.encode(&wasm);
    Some((glue, b64))
}

/// Render the self-contained dashboard HTML.
pub fn render_html(data_json: &str, generated_at: &str, wasm: Option<(String, String)>) -> String {
    let (wasm_glue, wasm_b64) = wasm.unwrap_or_default();
    IndexTemplate {
        generated_at: generated_at.to_string(),
        data_json: data_json.to_string(),
        piano_html: piano::piano_html(),
        has_wasm: !wasm_glue.is_empty(),
        wasm_glue,
        wasm_b64,
    }
    .render()
    .expect("render dashboard template")
}
