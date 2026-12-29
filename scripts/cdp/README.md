# CDP (headless Chromium) Dashboard Tests

End-to-end browser tests for the generated `index.html`, driven over the
Chrome DevTools Protocol with **no test framework** — plain Node + WebSocket.

Each test launches a fresh headless Chromium against the locally built page,
evaluates JS in it, prints one `PASS`/`FAIL` line per check, and exits
non-zero if anything fails (CI-friendly).

## Prerequisites

- Node.js ≥ 22 (built-in global `fetch` and `WebSocket`).
- A Chromium/Chrome binary on `PATH` as `chromium` (override with
  `CHROME_BIN`).

## Build first

The tests exercise the WASM bundle, so build the page first:

```sh
make            # builds the wasm + glue and writes ./index.html
```

## Run everything

```sh
scripts/cdp/run.sh            # smoke + hover + dark against ./index.html
scripts/cdp/run.sh /tmp/foo.html   # or test a specific build
```

Equivalently via make:

```sh
make test-cdp
```

## Run a single suite

```sh
node scripts/cdp/smoke.mjs        # charts render, piano/metrics/theme wiring
node scripts/cdp/hover.mjs        # tooltips on every chart + piano, above cursor
node scripts/cdp/dark.mjs         # dark mode persistence across reload
```

All three accept an optional path argument (default `index.html`).

## What each suite checks

| Suite   | Verifies |
|---------|----------|
| `smoke` | All 11 canvases have pixel content; piano keys carry `data-hits`/`data-pct`/`data-vel`; all-time metric cards match a `window.DATA` reference; calendar-day click sets the date picker; key filter re-scales and clears; a sparse key still renders every chart; calendar hover lights the overlay square; dark toggle re-renders charts and persists; velocity mode recolors keys; brush/range-picker wiring; zero console exceptions. |
| `hover` | Tooltips appear over the piano (content above the cursor), weekly trend, monthly totals, punchcard, key-usage heatmap, cumulative charts, histogram, calendar and hero sparkline; empty chart margins hide the tooltip; zero console exceptions. |
| `dark`  | Dark is the default, the preference persists through `localStorage` + reload, light/dark backgrounds apply, charts render in dark; zero console exceptions. |

## Configuration

| Env var     | Default      | Purpose                          |
|-------------|--------------|----------------------------------|
| `CHROME_BIN`| `chromium`   | Browser binary to launch.        |
| `CDP_PORT`  | `9333/9334/9335` | DevTools debugging port (per suite). |

## Notes

- Ports are per-suite so the three can be run back-to-back; the browser is
  killed after each suite.
- Coordinates in the hover tests are relative fractions of each canvas, so
  they stay valid across layout tweaks.
- The all-time metric cards are checked against a reference computation done
  directly over the page's embedded `window.DATA` (records), so a regression in
  the WASM metric aggregation is caught with no manual baseline values. Brush
  targets, the tested piano key, hit counts, and range-filter expectations are
  also derived from `window.DATA`, so nothing in the suites hardcodes personal
  archive data or dates.
- Each browser launches with a temporary `--user-data-dir`, and the suites poll
  for `window.pianoteq.ready` instead of using fixed boot sleeps.
- A sparse-key cross-filter check picks the least-played key with any hits and
  asserts every chart still renders pixel content (sub-minute values are kept
  as fractional minutes instead of rounding to zero).
