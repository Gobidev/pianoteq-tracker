#!/usr/bin/env node
// End-to-end smoke test: charts render, piano + metrics + theme wiring work.
import { resolveTarget, launchAndConnect } from './helpers.mjs';

const CH = [
  'timeOfDayChart',
  'dayOfWeekChart',
  'calendarChart',
  'punchcardChart',
  'keyTrendChart',
  'topNotesChart',
  'weeklyChart',
  'monthlyChart',
];

const port = Number(process.env.CDP_PORT || '9333');
const { ev, logs, close } = await launchAndConnect(resolveTarget(process.argv[2]), port);
const failures = [];
const check = (name, cond, detail = '') => {
  if (cond) console.log('PASS ' + name);
  else {
    failures.push(name);
    console.log('FAIL ' + name + (detail ? ' — ' + detail : ''));
  }
};

// 1. Every canvas has real pixel content (mean channel value > 0.05).
const coverage = JSON.parse(
  await ev(`JSON.stringify(${JSON.stringify(CH)}.map(id => {
    const c = document.getElementById(id);
    if (!c) return -1;
    const ctx = c.getContext('2d');
    const d = ctx.getImageData(0, 0, c.width, c.height).data;
    let sum = 0;
    for (let i = 0; i < d.length; i += 4) sum += d[i] + d[i + 1] + d[i + 2];
    return sum / d.length * 4 / 255;
  }))`),
);
for (const [i, id] of CH.entries()) {
  check(`chart ${id} has pixels`, coverage[i] > 0.05, 'mean=' + coverage[i].toFixed(2));
}

// 2. Piano keys carry rich tooltip data.
const key = JSON.parse(
  await ev(`JSON.stringify((() => {
    const k = document.getElementById('key-60');
    return { hits: k.dataset.hits, pct: k.dataset.pct, vel: k.dataset.vel };
  })())`),
);
check('piano data-hits', /[\d,]+/.test(key.hits) && Number(key.hits.replace(/,/g, '')) > 10000, key.hits);
check('piano data-pct', typeof key.pct === 'string' && key.pct.endsWith('%'), key.pct);
check('piano data-vel', Number(key.vel) > 0, key.vel);

// 3. All-time metric cards are populated. To assert exact values for your own
//    archive, set PIANOTEQ_METRICS_BASELINE to pipe-separated expected tokens,
//    e.g.  PIANOTEQ_METRICS_BASELINE='10h 0m|3|1,234' make test-cdp
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 300));
const metrics = await ev(
  `JSON.stringify([...document.querySelectorAll('.metric-value')].map(e => e.innerText).join(' | '))`,
);
const baseline = process.env.PIANOTEQ_METRICS_BASELINE;
if (baseline) {
  const tokens = baseline.split('|').map((t) => t.trim());
  check('all-time metrics match baseline', tokens.every((t) => metrics.includes(t)), metrics);
} else {
  const populated = JSON.parse(
    await ev(
      `JSON.stringify([...document.querySelectorAll('.metric-value')].map(e => e.innerText !== '—'))`,
    ),
  );
  check('all-time metric cards populated', populated.every(Boolean), metrics);
}

// 4. Clicking a calendar day jumps the date picker.
await ev(`(() => {
  const c = document.getElementById('calendarChart');
  const r = c.getBoundingClientRect();
  c.dispatchEvent(new MouseEvent('click', { clientX: r.left + r.width * 0.5, clientY: r.top + r.height * 0.28, bubbles: true }));
})()`);
await new Promise((r) => setTimeout(r, 200));
const picked = await ev(`document.getElementById('custom-date').value`);
check('calendar click sets date picker', /^\d{4}-\d{2}-\d{2}$/.test(picked), picked);

// 5. Dark toggle applies + re-renders charts + persists.
const before = await ev(`document.getElementById('calendarChart').toDataURL().slice(-32)`);
await ev(`document.getElementById('theme-toggle').click()`);
await new Promise((r) => setTimeout(r, 300));
check('dark toggle applied', (await ev(`document.documentElement.dataset.theme`)) === 'dark');
check('charts re-rendered for dark', before !== (await ev(`document.getElementById('calendarChart').toDataURL().slice(-32)`)));
check('theme persisted', (await ev(`localStorage.getItem('pianoteq-theme')`)) === 'dark');
await ev(`document.getElementById('theme-toggle').click()`);
await new Promise((r) => setTimeout(r, 300));

// 6. Piano mode switch recolors keys.
await ev(`window.pianoteq.set_piano_mode('velocity')`);
await new Promise((r) => setTimeout(r, 150));
const velBg = await ev(`document.getElementById('key-60').style.backgroundColor`);
check('velocity mode recolors key-60', velBg.includes('255'), velBg);

// 7. No uncaught console exceptions.
check('no console errors', logs.length === 0, logs.slice(0, 3).join('; '));

close();
console.log(failures.length ? `\n${failures.length} FAILED` : '\nAll checks passed');
process.exit(failures.length ? 1 : 0);
