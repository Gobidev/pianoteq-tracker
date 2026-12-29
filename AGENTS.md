# Agents.md — Project Knowledge Base

## Overview

Pianoteq Practice Tracker is a Rust workspace that scans Pianoteq's archived MIDI practice sessions and generates a single self-contained interactive HTML dashboard. The generated page embeds all data and the WebAssembly chart renderer, so it works directly from `file://` with no runtime dependencies, CDN, or network access.

The project is released into the public domain under the Unlicense (`LICENSE`; workspace license is `Unlicense`).

## Workspace Layout

- `crates/tracker-core` — I/O-free domain logic: filename parsing, MIDI parsing, session aggregation, date ranges, streaks, serialized data model. Heavily unit tested.
- `crates/tracker-cli` — the `pianoteq_tracker` binary/library: CLI parsing, archive scanning and incremental file store, watch mode, local live-reload HTTP server, Askama HTML generation, wasm embedding, and piano DOM generation.
- `crates/dashboard-wasm` — WebAssembly frontend: dataset filtering/aggregation, chart rendering over a `Canvas` abstraction, color scales, DOM interaction/exported JS API.
- `crates/tracker-cli/templates/index.html` — the entire dashboard page: CSS, layout, JS interaction wiring, and Askama placeholders for data/wasm/live-reload config.
- `scripts/cdp` — headless-browser end-to-end suites (`smoke`, `hover`, `dark`) driven over Chrome DevTools Protocol with plain Node.js.
- `packaging/aur` — Arch Linux packaging (`PKGBUILD`, `.SRCINFO`, systemd user service).
- `Makefile` — convenience build targets (`wasm`, `index`, `test-cdp`, `aur-srcinfo`, `clean`).
- `scripts/cdp/README.md` — browser test details and conventions.

## Architecture & Data Flow

1. **Discovery and parsing (CLI)**
   - `store::FileStore` recursively finds `.mid` files, parses filenames and MIDI bodies in parallel, and caches results by path with `(mtime, len)` stat signatures. `scan_with_cache()` optionally loads/saves a persistent JSON parse cache (`--cache-file` / `--no-cache`, default under XDG cache dir); corrupt or incompatible cache files are ignored and rewritten.
   - Pianoteq filenames encode session start date/time, note count, and duration. MIDI bodies provide per-key hit counts and velocity sums for MIDI notes 21–108 (88 keys).
   - `reconcile()` handles watch mode: only new/changed files are re-parsed; removed files are dropped; unparseable files stay cached so they are not retried continuously, and the persistent cache is rewritten after changes.

2. **Aggregation (`tracker-core`)**
   - `Ingest` merges sessions into daily `DayRecord`s.
   - Session count, longest session, and note/key data are attributed to the session's **start date**.
   - Practice duration is split hour-by-hour across calendar dates, so sessions crossing midnight contribute duration and hour buckets to both dates.
   - Output is serialized as compact `DayRecordJson` + `SessionRecordJson` structures inside `DashboardData`.

3. **HTML generation (CLI)**
   - `build_and_write` serializes `DashboardData` to JSON, renders the Askama template, writes the output HTML file, and (when serving) publishes the HTML/version to the live-reload server.
   - The wasm-bindgen JS glue and `.wasm` binary are inlined as base64; the glue is rewritten to work inside an inline module script.
   - If wasm build outputs are missing, the CLI warns and still generates a page with blank charts.

4. **Watch mode & live reload (CLI)**
   - `--watch` uses a debounced filesystem watcher; archive changes trigger incremental reconcile + regeneration.
   - `--serve [ADDR]` (requires `--watch`, default `127.0.0.1:8787`) runs a tiny local HTTP server:
     - `/` serves the latest dashboard HTML,
     - `/version` exposes a generation string,
     - the page polls `/version` and reloads when it changes,
     - selected timeframe/date range and active key filter persist across reload in `sessionStorage`.
   - The output HTML file is still written in serve mode.

5. **Browser-side behavior (`dashboard-wasm` + template JS)**
   - `Dataset` stores records/sessions, applies the selected inclusive date range and optional single-key cross-filter.
   - `aggregate()` derives `RangeStats` from the filtered records: time-of-day, weekday, punchcard, weekly/daily series and notes, per-key weekly/daily minutes, top notes, total hits and average velocity.
   - Charts are pure drawing functions over the `Canvas` trait, with separate hit-testing functions for tooltips/brushing. Shared geometry must stay consistent between drawing, hit-testing, and JS overlay usage.
   - JS glue in the template handles controls, date picker, brushing, keyboard shortcuts, theme persistence, detail overlay, and live reload polling.

## Important Design Decisions / Invariants

- **Single-file output**: never introduce external runtime assets, CDNs, or network dependencies into the generated page.
- **Key cross-filtering is an approximation**: per-key practice time is derived from each day's share of hits (per-key seconds are not stored). Values stay fractional so rare keys still render; avoid rounding to whole minutes before aggregation.
- **Scope of filters**:
  - Time-of-day, weekday, punchcard, weekly trend, histogram, cumulative time/notes, hero/metrics, insights, and calendar respond to key filtering.
  - The per-key cumulative chart and `hits`/`top_notes` remain unfiltered (the top-note insight is hidden while a key filter is active).
  - Monthly totals are intentionally all-time and ignore the selected timeframe.
  - Calendar defaults to the 365-day window ending at the latest record, with a year selector for full Jan–Dec archive years; JS also persists the chosen year in `sessionStorage`.
  - Session-level stats are start-date attributed; duration is midnight-split.
- **Dates & time**: ISO `YYYY-MM-DD` strings compare lexically for range filtering. Browser-local dates matter for Today/This Week/This Month and streaks; use local date helpers rather than UTC conversions for user-calendar semantics.
- **Wasm-bindgen pinning**: `dashboard-wasm` pins exact `wasm-bindgen`, `js-sys`, and `web-sys` versions. The wasm-bindgen CLI version used at build time must match the pinned crate version. When bumping them, update `README.md`, `packaging/aur/PKGBUILD` behavior assumptions, and regenerate wasm outputs.
- **Data independence in tests**: browser suites derive expected values and interaction coordinates from embedded `window.DATA`; do not hardcode personal archive totals, dates, or geometry assumptions. Chart checks should remain layout/data independent where practical.
- **Theme**: dark is the default; user choice persists in `localStorage`. Charts receive theme chrome colors from Rust via `Theme`.
- **Accessibility/UI**: keep keyboard shortcuts (`1–4`, arrows, `t`, `Esc`), detail overlay, and tooltip positioning/behavior intact when changing the template.

## Build & Development

Prerequisites:
- Rust 1.91+ with `wasm32-unknown-unknown` target.
- Matching `wasm-bindgen-cli` (see `README.md` for the current pinned version).

Common commands:
- `make` — build wasm + wasm-bindgen glue and generate `index.html` from the default archive.
- `make ARCHIVE=... OUT=...` — override archive/output paths.
- `cargo test --workspace` — Rust unit/integration tests.
- `cargo clippy --workspace --all-targets -- -D warnings` and `cargo fmt --all -- --check` — lints/formatting.
- `make test-cdp` — build then run browser suites (requires Node.js 22+ and Chromium/Chrome; see `scripts/cdp/README.md` for env vars like `CHROME_BIN`, `CDP_PORT`).
- `make aur-srcinfo` — regenerate `packaging/aur/.SRCINFO` with `makepkg --printsrcinfo`.

Build notes:
- `CARGO_TARGET_DIR` may be set; Makefile derives target paths accordingly.
- wasm glue/binaries land in `crates/tracker-cli/wasm` (gitignored/generated) and are embedded into the HTML by the CLI.
- `wasm-bindgen --target web --no-typescript` is used; no TypeScript definitions are generated.

## Adding or Changing Features

- **New chart**:
  1. Add a pure chart module under `crates/dashboard-wasm/src/charts/` using `Canvas` + `Theme`.
  2. Add any needed data to `RangeStats` in `data.rs`.
  3. Wire draw + hit-test paths in `charts/mod.rs` and add the canvas id to `CHART_IDS` in `lib.rs`.
  4. Add the canvas/card markup (and detail-overlay button if appropriate) in the template, plus CSS/JS if interactive.
  5. Extend Rust tests where logic is pure, and browser tests if user-visible behavior matters.
- **New CLI option**: keep `Args` clap derive docs clear; watch/serve options interact with lifecycle in `run()` and `watch::watch()`.
- **Data model changes**: update both `tracker-core` JSON structs and `dashboard-wasm` consumers; preserve compact serialized field names unless intentionally migrating.
- **Packaging changes**: keep `packaging/aur/PKGBUILD`, its service file checksum, and `.SRCINFO` in sync; service must continue to run `--watch --serve` for live reload.

## Testing Philosophy

- Prefer tests for pure logic in `tracker-core` and `dashboard-wasm` (data aggregation, filtering, parsing, formatting, color/geometry helpers).
- Integration tests in `tracker-cli/tests/cli.rs` build fixture MIDI trees in temp directories, verify HTML contents, and exercise incremental reconcile (new/modified/removed files).
- Browser suites verify rendering pixels, metrics parity against `window.DATA`, interaction wiring, tooltips, theming, and absence of JS errors. Keep them runnable against any archive.
- Live-reload behavior can be verified by running `--watch --serve` against a temp archive copy and observing `/version`/page updates.

## Gotchas

- Placing new files in the template's main script must keep Askama syntax valid; `{{ ...|safe }}` is used for JSON and embedded wasm.
- Never trust fixed canvas layout fractions for hit-testing across changes; use shared geometry or embedded cell rects.
- When editing the systemd service in `packaging/aur`, update its hash in `PKGBUILD` (`sha256sums`) and regenerate `.SRCINFO`.
- Do not lose deterministic ordering in aggregation (records are chronologically sorted; sessions tie-break by start/end/notes).
- Keep all user-facing archive paths configurable via CLI flags/env (`PIANOTEQ_WASM_DIR`, `--input`, `--output`, etc.); do not bake machine-specific paths into code or docs.
