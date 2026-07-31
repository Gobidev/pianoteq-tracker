# CDP (headless Chromium) Dashboard Tests

End-to-end browser tests for the generated `index.html`, driven over the
Chrome DevTools Protocol with **no test framework** — plain Node + WebSocket.

Each test launches a fresh headless Chromium against the locally built page,
evaluates JS in it, prints one `PASS`/`FAIL` line per check, and exits
non-zero if anything fails (CI-friendly).

## Prerequisites

- Node.js ≥ 18 (global `fetch` and `WebSocket`).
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
| `smoke` | All 8 canvases have pixel content; piano keys carry `data-hits`/`data-pct`/`data-vel`; all-time metric cards; calendar-day click sets the date picker; dark toggle re-renders charts and persists; velocity mode recolors keys; zero console exceptions. |
| `hover` | Tooltips appear over the piano (content above the cursor), weekly trend, monthly totals, punchcard, key-usage heatmap and calendar; empty chart margins hide the tooltip; zero console exceptions. |
| `dark`  | Theme starts light, persists through `localStorage` + reload, dark backgrounds apply, charts render in dark; zero console exceptions. |

## Configuration

| Env var     | Default      | Purpose                          |
|-------------|--------------|----------------------------------|
| `CHROME_BIN`| `chromium`   | Browser binary to launch.        |
| `CDP_PORT`  | `9333/9334/9335` | DevTools debugging port (per suite). |
| `PIANOTEQ_METRICS_BASELINE` | unset | Pipe-separated expected metric-card tokens (`smoke.mjs`); when unset, the suite only checks the cards are populated. |

## Notes

- Ports are per-suite so the three can be run back-to-back; the browser is
  killed after each suite.
- Coordinates in the hover tests are relative fractions of each canvas, so
  they stay valid across layout tweaks.
- `smoke.mjs` does not hardcode any personal data. If you want exact-value
  assertions against your own archive, pass `PIANOTEQ_METRICS_BASELINE` (see
  the config table) — it defaults to a privacy-safe "cards are populated"
  check.
