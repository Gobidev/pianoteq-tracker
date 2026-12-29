// Shared helpers for the headless-Chromium (CDP) dashboard tests.
//
// Each test launches a fresh headless Chromium against a locally built
// index.html, drives it over the DevTools protocol, and reports PASS/FAIL
// lines (exiting non-zero on any failure so it can be used in CI).
//
// Usage:  node scripts/cdp/<test>.mjs [path/to/index.html]
//   - The HTML path defaults to `index.html` at the repo root.
//   - CHROME_BIN  (default `chromium`)  overrides the browser binary.
//   - CDP_PORT    (default 9333..9335 per test) overrides the debug port.

import { spawn } from 'node:child_process';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '../..');

/** Absolute `file://` URL for the page under test. */
export function resolveTarget(pathArg) {
  const p = pathArg || 'index.html';
  const abs = path.isAbsolute(p) ? p : path.join(repoRoot, p);
  return `file://${abs}`;
}

/**
 * Launch headless Chromium on `target`, wait for the page, and return
 * `{ ev, logs, close }`:
 *   - `ev(expr)` evaluates a JS expression in the page and returns its value.
 *   - `logs`    collects any uncaught exceptions thrown in the page.
 *   - `close()` kills the browser.
 */
export async function launchAndConnect(target, port) {
  const chromeBin = process.env.CHROME_BIN || 'chromium';
  const chrome = spawn(
    chromeBin,
    ['--headless=new', '--no-sandbox', '--disable-gpu', `--remote-debugging-port=${port}`, target],
  );
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

  let ws;
  for (let i = 0; i < 40; i++) {
    await sleep(250);
    try {
      const list = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      const page = list.find((t) => t.type === 'page');
      if (page) {
        ws = new WebSocket(page.webSocketDebuggerUrl);
        break;
      }
    } catch {
      /* not up yet */
    }
  }
  if (!ws) {
    chrome.kill();
    throw new Error(`could not connect to Chromium on port ${port} (is ${chromeBin} installed?)`);
  }
  await new Promise((resolve, reject) => {
    ws.onopen = resolve;
    ws.onerror = () => reject(new Error('DevTools WebSocket connection failed'));
  });

  let id = 0;
  const pending = new Map();
  const logs = [];
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) {
      pending.get(m.id)(m.result);
      pending.delete(m.id);
    } else if (m.method === 'Runtime.exceptionThrown') {
      logs.push(String(m.params.exceptionDetails.exception?.description ?? ''));
    }
  };
  const send = (method, params = {}) =>
    new Promise((r) => {
      const i = ++id;
      pending.set(i, r);
      ws.send(JSON.stringify({ id: i, method, params }));
    });

  await send('Runtime.enable');
  await sleep(3000); // let the page boot + wasm init

  const ev = async (expr) =>
    (await send('Runtime.evaluate', { expression: expr, returnByValue: true })).result.value;

  return {
    ev,
    logs,
    close: () => {
      ws.close();
      chrome.kill();
    },
  };
}
