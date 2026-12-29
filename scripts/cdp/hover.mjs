#!/usr/bin/env node
// Hover/tooltip test: every chart and the piano shows a tooltip on hover,
// tooltips sit above the cursor, and empty margins hide them.
import { resolveTarget, launchAndConnect } from './helpers.mjs';

const port = Number(process.env.CDP_PORT || '9334');
const { ev, logs, close } = await launchAndConnect(resolveTarget(process.argv[2]), port);
const failures = [];
const check = (name, cond, detail = '') => {
  if (cond) console.log('PASS ' + name);
  else {
    failures.push(name);
    console.log('FAIL ' + name + (detail ? ' — ' + detail : ''));
  }
};

// Dispatch a mousemove at a fraction of a canvas; returns the tooltip state.
await ev(`window.__hover = (id, fx, fy) => {
  const c = document.getElementById(id);
  const r = c.getBoundingClientRect();
  c.dispatchEvent(new MouseEvent('mousemove', { clientX: r.left + fx * r.width, clientY: r.top + fy * r.height, bubbles: true }));
}`);
const tip = async () =>
  JSON.parse(
    await ev(`JSON.stringify({
      display: document.getElementById('tooltip').style.display,
      text: document.getElementById('tooltip').textContent,
    })`),
  );

// 1. Piano key tooltip shows content above the cursor. Pick a played key
//    dynamically so the suite works with any archive.
const hoverMidi = Number(
  await ev(`(() => {
    const totals = Array.from({ length: 88 }, (_, i) =>
      window.DATA.records.reduce((s, r) => s + (r.hits[i] || 0), 0));
    const idx = totals.findIndex((v) => v > 0);
    return idx < 0 ? 60 : 21 + idx;
  })()`),
);
const piano = JSON.parse(
  await ev(`(() => {
    const key = document.getElementById('key-${hoverMidi}');
    const r = key.getBoundingClientRect();
    const cx = r.left + 5, cy = r.top + 5;
    key.dispatchEvent(new MouseEvent('mouseenter', { clientX: cx, clientY: cy, bubbles: true }));
    key.dispatchEvent(new MouseEvent('mousemove', { clientX: cx, clientY: cy, bubbles: true }));
    const tip = document.getElementById('tooltip');
    return JSON.stringify({
      display: tip.style.display,
      text: tip.innerText,
      clientY: cy,
      tipTop: parseFloat(tip.style.top),
      tipBottom: parseFloat(tip.style.top) + tip.getBoundingClientRect().height,
    });
  })()`),
);
check('piano tooltip shows', piano.display === 'block', piano.display);
check('piano tooltip content', piano.text.includes('hits') && piano.text.includes('avg velocity'), piano.text.replace(/\n/g, ' / '));
check('piano tooltip above cursor', piano.tipBottom < piano.clientY, JSON.stringify(piano));

// 2. Weekly trend + monthly practice tooltips.
await ev(`window.__hover('weeklyChart', 0.5, 0.5)`);
await new Promise((r) => setTimeout(r, 80));
let t = await tip();
check('weekly tooltip', t.display === 'block' && /\d{4}-\d{2}-\d{2}/.test(t.text), t.text);

await ev(`window.__hover('monthlyChart', 0.3, 0.5)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('monthly tooltip', t.display === 'block' && /\d{4}-\d{2}/.test(t.text), t.text);

// 3. Punchcard: busy cell shows, margin hides.
await ev(`window.__hover('punchcardChart', (11.5) / 24, (4.5) / 7)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('punchcard tooltip', t.display === 'block' && t.text.includes('—'), t.text);
await ev(`window.__hover('punchcardChart', 0.999, 0.5)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('punchcard margin hides', t.display === 'none', t.display);

// 4. Keygrid: data cell shows, top margin hides.
await ev(`window.__hover('keyTrendChart', 0.1, 39.5 / 88)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('keygrid tooltip', t.display === 'block' && t.text.includes('notes'), t.text);
await ev(`window.__hover('keyTrendChart', 0.3, 0.02)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('keygrid margin hides', t.display === 'none', t.display);

// 5. Calendar hover.
await ev(`window.__hover('calendarChart', 0.5, 0.28)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('calendar tooltip', t.display === 'block' && t.text.includes('—'), t.text);

// 5b. Cumulative (week label) + histogram (bucket label) + hero sparkline.
await ev(`window.__hover('cumulativeChart', 0.5, 0.5)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('cumulative tooltip', t.display === 'block' && t.text.includes('practice') && t.text.includes('notes'), t.text);

// 5c. Per-key cumulative hover highlight: capture the clean baseline first,
// then hovering the chart re-renders with the nearest line highlighted, and
// leaving restores the baseline render.
const kcBase = await ev(`document.getElementById('keyCumulativeChart').toDataURL()`);
await ev(`window.__hover('keyCumulativeChart', 0.5, 0.5)`);
await new Promise((r) => setTimeout(r, 120));
t = await tip();
check('keyCumulative tooltip', t.display === 'block' && t.text.includes('—'), t.text);
const kcHover = await ev(`document.getElementById('keyCumulativeChart').toDataURL()`);
check('keyCumulative hover highlights line', kcHover !== kcBase);
await ev(`window.__hover('keyCumulativeChart', 0.99, 0.02)`);
await new Promise((r) => setTimeout(r, 120));
const kcRestored = await ev(`document.getElementById('keyCumulativeChart').toDataURL()`);
check('keyCumulative highlight clears on leave', kcRestored === kcBase);

await ev(`window.__hover('histogramChart', 0.1, 0.5)`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('histogram tooltip', t.display === 'block' && t.text.includes('sessions'), t.text);

// Hero sparkline tooltip (drawn in JS).
await ev(`(() => {
  const c = document.getElementById('heroSpark');
  const r = c.getBoundingClientRect();
  c.dispatchEvent(new MouseEvent('mousemove', { clientX: r.left + r.width * 0.5, clientY: r.top + 5, bubbles: true }));
})()`);
await new Promise((r) => setTimeout(r, 80));
t = await tip();
check('hero sparkline tooltip', t.display === 'block' && /\d{4}-\d{2}-\d{2}/.test(t.text), t.text);

// 6. No uncaught console exceptions.
check('no console errors', logs.length === 0, logs.slice(0, 3).join('; '));

await close();
console.log(failures.length ? `\n${failures.length} FAILED` : '\nAll checks passed');
process.exit(failures.length ? 1 : 0);
