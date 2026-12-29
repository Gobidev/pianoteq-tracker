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
import { mkdtempSync, rmSync } from 'node:fs';
import os from 'node:os';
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
 * `{ ev, logs, waitReady, close }`:
 *   - `ev(expr)` evaluates a JS expression in the page and returns its value.
 *   - `logs`     collects any uncaught exceptions thrown in the page.
 *   - `waitReady(predicate?)` polls until `window.pianoteq.ready` (or a custom
 *     JS boolean predicate) is true.
 *   - `close()`  kills the browser, waits for it to exit and removes its
 *     temporary profile.
 */
export async function launchAndConnect(target, port) {
  const chromeBin = process.env.CHROME_BIN || 'chromium';
  const profileDir = mkdtempSync(path.join(os.tmpdir(), 'pianoteq-cdp-'));
  const chrome = spawn(
    chromeBin,
    [
      '--headless=new',
      '--no-sandbox',
      '--disable-gpu',
      `--user-data-dir=${profileDir}`,
      `--remote-debugging-port=${port}`,
      target,
    ],
  );
  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  let exited = false;
  const exitPromise = new Promise((resolve) => {
    chrome.once('exit', () => {
      exited = true;
      resolve();
    });
    chrome.once('error', () => resolve());
  });
  const cleanup = () => {
    try {
      rmSync(profileDir, { recursive: true, force: true });
    } catch {
      /* best effort */
    }
  };
  const killChrome = () => {
    if (exited) return;
    try {
      chrome.kill('SIGKILL');
    } catch {
      /* already gone */
    }
  };
  const onProcessExit = () => {
    killChrome();
    cleanup();
  };
  process.once('exit', onProcessExit);
  const abort = async () => {
    process.off('exit', onProcessExit);
    killChrome();
    await Promise.race([exitPromise, sleep(1000)]);
    cleanup();
  };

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
    await abort();
    throw new Error(`could not connect to Chromium on port ${port} (is ${chromeBin} installed?)`);
  }
  try {
    await new Promise((resolve, reject) => {
      ws.onopen = resolve;
      ws.onerror = () => reject(new Error('DevTools WebSocket connection failed'));
    });
  } catch (e) {
    await abort();
    throw e;
  }

  let id = 0;
  const pending = new Map();
  const logs = [];
  const rejectPending = (err) => {
    for (const entry of pending.values()) {
      clearTimeout(entry.timer);
      entry.reject(err);
    }
    pending.clear();
  };
  ws.onmessage = (e) => {
    const m = JSON.parse(e.data);
    if (m.id && pending.has(m.id)) {
      const entry = pending.get(m.id);
      pending.delete(m.id);
      clearTimeout(entry.timer);
      if (m.error) entry.reject(new Error(`CDP error: ${m.error.message || JSON.stringify(m.error)}`));
      else entry.resolve(m.result);
    } else if (m.method === 'Runtime.exceptionThrown') {
      logs.push(String(m.params.exceptionDetails.exception?.description ?? ''));
    }
  };
  ws.onclose = () => rejectPending(new Error('DevTools WebSocket closed'));
  const send = (method, params = {}) =>
    new Promise((resolve, reject) => {
      const i = ++id;
      const timer = setTimeout(() => {
        pending.delete(i);
        reject(new Error(`CDP ${method} timed out`));
      }, 15000);
      pending.set(i, { resolve, reject, timer });
      try {
        ws.send(JSON.stringify({ id: i, method, params }));
      } catch (e) {
        clearTimeout(timer);
        pending.delete(i);
        reject(e);
      }
    });

  const waitReady = async (predicate = '!!(window.pianoteq && window.pianoteq.ready)') => {
    let lastErr = null;
    for (let i = 0; i < 100; i++) {
      try {
        const res = await send('Runtime.evaluate', {
          expression: predicate,
          returnByValue: true,
        });
        if (res?.result?.value) return;
        lastErr = null;
      } catch (e) {
        // Evaluation can fail while the document is navigating; retry.
        lastErr = e;
      }
      await sleep(100);
    }
    throw new Error(
      'timed out waiting for dashboard wasm to initialize' +
        (lastErr ? `: ${lastErr.message}` : ''),
    );
  };

  try {
    await send('Runtime.enable');
    await waitReady();
  } catch (e) {
    await abort();
    throw e;
  }

  const ev = async (expr) => {
    const res = await send('Runtime.evaluate', { expression: expr, returnByValue: true });
    if (res.exceptionDetails) {
      const detail =
        res.exceptionDetails.exception?.description || res.exceptionDetails.text || 'unknown';
      throw new Error(`page evaluation failed: ${detail}`);
    }
    return res.result?.value;
  };

  return {
    ev,
    logs,
    waitReady,
    close: async () => {
      process.off('exit', onProcessExit);
      try {
        ws.close();
      } catch {
        /* already closed */
      }
      killChrome();
      await Promise.race([exitPromise, sleep(1000)]);
      cleanup();
    },
  };
}
