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
  'histogramChart',
  'cumulativeChart',
  'keyCumulativeChart',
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

// 2. Piano keys carry rich tooltip data matching the embedded records.
const key = JSON.parse(
  await ev(`JSON.stringify((() => {
    const totals = Array.from({ length: 88 }, (_, i) =>
      window.DATA.records.reduce((s, r) => s + (r.hits[i] || 0), 0));
    const idx = totals.findIndex((v) => v > 0);
    if (idx < 0) return { missing: true };
    const midi = 21 + idx;
    const k = document.getElementById('key-' + midi);
    return { midi, idx, hits: k.dataset.hits, expected: totals[idx], pct: k.dataset.pct, vel: k.dataset.vel };
  })())`),
);
const testMidi = key.missing ? 60 : key.midi;
check(
  'piano data-hits',
  !key.missing && /^[\d,]+$/.test(key.hits) && Number(key.hits.replace(/,/g, '')) === key.expected && key.expected > 0,
  `${key.hits} (want ${key.expected})`,
);
check('piano data-pct', typeof key.pct === 'string' && key.pct.endsWith('%'), key.pct);
check('piano data-vel', Number(key.vel) > 0, key.vel);

// 3. All-time metric cards are populated, and the wasm metric math matches a
//    reference computation done directly over `window.DATA` (the embedded
//    records), so a regression in the aggregation is caught without any manual
//    baseline values.
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 300));
const metrics = JSON.parse(await ev(`window.pianoteq.metrics()`));
const expected = JSON.parse(
  await ev(`JSON.stringify((() => {
  const recs = window.DATA.records;
  let practice_time = 0, sessions = 0, total_notes = 0, max_session = 0;
  for (const r of recs) {
    practice_time += r.secs;
    sessions += r.sessions;
    total_notes += r.notes;
    max_session = Math.max(max_session, r.max);
  }
  const active_days = recs.length;
  const avg_session = sessions > 0 ? Math.round(practice_time / sessions) : 0;
  const keys_per_min = practice_time > 0 ? Math.round(total_notes / (practice_time / 60) * 10) / 10 : 0;
  const now = new Date();
  const tstr = now.getFullYear() + '-' + String(now.getMonth() + 1).padStart(2, '0') + '-' + String(now.getDate()).padStart(2, '0');
  const uniq = [...new Set(recs.map(r => r.d))].sort();
  const dayN = (s) => Math.floor(Date.parse(s + 'T00:00:00') / 86400000);
  let best = 0, cur = 0;
  if (uniq.length) {
    let run = 1; best = 1;
    for (let i = 1; i < uniq.length; i++) {
      if (dayN(uniq[i]) - dayN(uniq[i - 1]) === 1) { run++; best = Math.max(best, run); } else run = 1;
    }
    const last = uniq[uniq.length - 1];
    if (dayN(tstr) - dayN(last) <= 1) {
      cur = 1;
      for (let i = uniq.length - 1; i > 0; i--) {
        if (dayN(uniq[i]) - dayN(uniq[i - 1]) === 1) cur++; else break;
      }
    }
  }
  return { practice_time, sessions, active_days, max_session, total_notes, avg_session, keys_per_min, streak_now: cur, streak_best: best };
})())`),
);
const metricFields = Object.keys(expected);
check(
  'all-time metrics match DATA-derived reference',
  metricFields.every((f) => metrics[f] === expected[f]),
  metricFields.map((f) => f + '=' + metrics[f] + (metrics[f] === expected[f] ? '' : ' (want ' + expected[f] + ')')).join(', '),
);
const populated = await ev(
  `JSON.stringify([...document.querySelectorAll('.metric-value')].map(e => e.innerText !== '—'))`,
);
check('all-time metric cards populated', JSON.parse(populated).every(Boolean), JSON.parse(populated).join(','));

// 3b. Actionable insights panel is populated for the selected range.
const insightState = JSON.parse(
  await ev(`JSON.stringify((() => {
    const items = [...document.querySelectorAll('#insight-list .insight')];
    return { count: items.length, text: document.getElementById('insight-list').innerText };
  })())`),
);
check(
  'insights panel populated',
  insightState.count > 0 && insightState.text.trim().length > 0,
  `${insightState.count} items: ${insightState.text.replace(/\n/g, ' / ')}`,
);

// 4. Clicking a calendar day jumps the range picker.
const clickedCell = JSON.parse(
  await ev(`JSON.stringify((() => {
    const cells = JSON.parse(window.pianoteq.calendar_cells());
    const cell = cells[Math.floor(cells.length / 2)];
    const c = document.getElementById('calendarChart');
    const r = c.getBoundingClientRect();
    c.dispatchEvent(new MouseEvent('click', {
      clientX: r.left + cell.x + cell.w / 2,
      clientY: r.top + cell.y + cell.h / 2,
      bubbles: true,
    }));
    return { date: cell.d, picked: document.getElementById('custom-start').value };
  })())`),
);
check('calendar click sets date picker', clickedCell.picked === clickedCell.date, `${clickedCell.picked} (want ${clickedCell.date})`);
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 200));

// 5. Dark mode (default is dark): toggle to light and back; charts + storage
//    follow. Checks are default-agnostic.
const before = await ev(`document.getElementById('calendarChart').toDataURL().slice(-32)`);
const initialTheme = await ev(`document.documentElement.dataset.theme`);
await ev(`document.getElementById('theme-toggle').click()`);
await new Promise((r) => setTimeout(r, 300));
const flipped = await ev(`document.documentElement.dataset.theme`);
check('theme toggle flips', flipped !== initialTheme, initialTheme + ' -> ' + flipped);
check('charts re-rendered on toggle', before !== (await ev(`document.getElementById('calendarChart').toDataURL().slice(-32)`)));
check('theme persisted', (await ev(`localStorage.getItem('pianoteq-theme')`)) === flipped);
await ev(`document.getElementById('theme-toggle').click()`);
await new Promise((r) => setTimeout(r, 300));

// 6. Piano mode switch recolors keys.
await ev(`window.pianoteq.set_piano_mode('velocity')`);
await new Promise((r) => setTimeout(r, 150));
const velBg = await ev(`document.getElementById('key-${testMidi}').style.backgroundColor`);
check('velocity mode recolors played key', velBg.includes('255'), velBg);
await ev(`window.pianoteq.set_piano_mode('hits')`);
await new Promise((r) => setTimeout(r, 150));

// 7. Hero summary populated for the range.
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 300));
const heroAll = JSON.parse(
  await ev(`JSON.stringify({ time: document.getElementById('hero-time').innerText, delta: document.getElementById('hero-delta').innerText })`),
);
check('hero shows practice time', /^(\d+h( \d+m)?|\d+m|\d+s)$/.test(heroAll.time), heroAll.time);
check('all-time has no previous period', heroAll.delta === '', heroAll.delta);
await ev(`document.getElementById('btn-month').click()`);
await new Promise((r) => setTimeout(r, 300));
const heroMonth = JSON.parse(
  await ev(`JSON.stringify({ time: document.getElementById('hero-time').innerText, delta: document.getElementById('hero-delta').innerText })`),
);
check('hero month shows previous-period delta', heroMonth.delta.includes('vs previous'), heroMonth.delta);
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 200));

// 8. Cross-filter: clicking a piano key filters + re-scales charts, and clears.
const calBefore = await ev(`document.getElementById('calendarChart').toDataURL()`);
const dowBefore = await ev(`document.getElementById('dayOfWeekChart').toDataURL()`);
await ev(`(() => {
  const k = document.getElementById('key-${testMidi}');
  k.dispatchEvent(new MouseEvent('click', { bubbles: true }));
})()`);
await new Promise((r) => setTimeout(r, 250));
const filterChip = await ev(`document.getElementById('filter-chip').innerText`);
const filteredKeyName = await ev(`window.pianoteq.current_key()`);
check('key filter chip appears', !!filteredKeyName && filterChip.includes(filteredKeyName), filterChip);
const calFiltered = await ev(`document.getElementById('calendarChart').toDataURL()`);
check('calendar re-scales on filter', calFiltered !== calBefore);
const dowFiltered = await ev(`document.getElementById('dayOfWeekChart').toDataURL()`);
check('day-of-week adheres to filter', dowFiltered !== dowBefore);
const filteredTime = Number(JSON.parse(await ev(`window.pianoteq.metrics()`)).practice_time);
const expectedFilteredTime = Number(
  await ev(`(() => {
    let total = 0;
    const idx = ${testMidi} - 21;
    for (const r of window.DATA.records) {
      const hits = r.hits.reduce((a, b) => a + b, 0);
      if (hits > 0) total += Math.floor(r.secs * ((r.hits[idx] || 0) / hits));
    }
    return total;
  })()`),
);
check(
  'metrics filter to the key',
  filteredTime > 0 && filteredTime === expectedFilteredTime,
  `got=${filteredTime} want=${expectedFilteredTime}`,
);
await ev(`document.getElementById('clear-filter').click()`);
await new Promise((r) => setTimeout(r, 250));
check('filter clears', (await ev(`document.getElementById('filter-chip').classList.contains('hidden')`)));
const calAfter = await ev(`document.getElementById('calendarChart').toDataURL()`);
check('calendar restores after clear', calAfter === calBefore);

// 8a. Keyboard activation (Enter/Space) on a piano key applies the same filter.
await ev(`document.getElementById('key-${testMidi}').dispatchEvent(new KeyboardEvent('keydown', { key: 'Enter', bubbles: true }))`);
await new Promise((r) => setTimeout(r, 250));
check(
  'keyboard activates piano key filter',
  (await ev(`window.pianoteq.current_key()`)) === filteredKeyName,
  await ev(`document.getElementById('filter-chip').innerText`),
);
await ev(`document.getElementById('clear-filter').click()`);
await new Promise((r) => setTimeout(r, 250));

// 8b. Filtering by a rarely-played key must still render every chart: fractional
//     minutes keep sub-minute per-key values from rounding to zero.
await ev(`(() => {
  let best = null, midi = null;
  for (const k of document.querySelectorAll('.white-key, .black-key')) {
    const hits = Number(k.dataset.hits.replace(/,/g, ''));
    if (hits > 0 && (!best || hits < best)) { best = hits; midi = Number(k.id.replace('key-', '')); }
  }
  document.getElementById('key-' + midi).dispatchEvent(new MouseEvent('click', { bubbles: true }));
})()`);
await new Promise((r) => setTimeout(r, 250));
const sparseName = await ev(`window.pianoteq.current_key()`);
const sparseCoverage = JSON.parse(
  await ev(`JSON.stringify(['timeOfDayChart','dayOfWeekChart','weeklyChart','punchcardChart','calendarChart'].map(id => {
    const ctx = document.getElementById(id).getContext('2d');
    const d = ctx.getImageData(0, 0, ctx.canvas.width, ctx.canvas.height).data;
    let sum = 0;
    for (let i = 0; i < d.length; i += 4) sum += d[i] + d[i + 1] + d[i + 2];
    return sum / d.length * 4 / 255;
  }))`),
);
check('sparse key filter renders charts', sparseCoverage.every((v) => v > 0.01), 'key=' + sparseName + ' [' + sparseCoverage.map((v) => v.toFixed(2)).join(', ') + ']');
await ev(`document.getElementById('clear-filter').click()`);
await new Promise((r) => setTimeout(r, 250));

// 9. The range picker button reflects the range; no URL hash state is kept.
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 200));
const pickerLabel = await ev(`document.getElementById('range-picker-btn').innerText`);
check('range picker shows All Time', pickerLabel === 'All Time', pickerLabel);
const noHash = await ev(`location.hash`);
check('no url hash state', noHash === '', noHash);

// 9.1 Calendar enhancement: year selector switches between full archive years
//     and the default rolling 365-day window.
const calYearTest = JSON.parse(
  await ev(`JSON.stringify((() => {
    const sel = document.getElementById('calendar-year');
    const optionYears = [...sel.options].map(o => o.value);
    const target = [...new Set(window.DATA.records.map(r => r.d.slice(0, 4)))]
      .filter(y => optionYears.includes(y))
      .sort()
      .pop();
    let yearCells = null;
    if (target) {
      sel.value = target;
      sel.dispatchEvent(new Event('change', { bubbles: true }));
      const cs = JSON.parse(window.pianoteq.calendar_cells());
      yearCells = {
        count: cs.length,
        first: cs[0]?.d,
        last: cs[cs.length - 1]?.d,
        allInYear: cs.every(c => c.d.startsWith(target)),
      };
    }
    sel.value = '';
    sel.dispatchEvent(new Event('change', { bubbles: true }));
    const defCells = JSON.parse(window.pianoteq.calendar_cells());
    return { optionYears, target, yearCells, defCount: defCells.length };
  })())`),
);
check(
  'calendar year selector populated',
  calYearTest.optionYears.includes('') && !!calYearTest.target,
  calYearTest.optionYears.join(','),
);
check(
  'calendar year view shows full year',
  !calYearTest.target ||
    (calYearTest.yearCells.allInYear &&
      calYearTest.yearCells.count >= 365 &&
      calYearTest.yearCells.first.endsWith('-01-01') &&
      calYearTest.yearCells.last.endsWith('-12-31')),
  JSON.stringify(calYearTest.yearCells),
);
check('calendar resets to 365-day view', calYearTest.defCount === 365, String(calYearTest.defCount));

// 9a. Shift arrows move quick timeframes too (Today -> yesterday).
const shifted = JSON.parse(
  await ev(`JSON.stringify((() => {
    const y = new Date();
    y.setDate(y.getDate() - 1);
    const yesterday = isoLocal(y);
    document.getElementById('btn-today').click();
    shiftRange(-1);
    const s = document.getElementById('custom-start').value;
    const e = document.getElementById('custom-end').value;
    return { yesterday, s, e };
  })())`),
);
check(
  'shift arrows move quick timeframe',
  shifted.s === shifted.yesterday && shifted.e === shifted.yesterday,
  `${shifted.s} → ${shifted.e} (want ${shifted.yesterday})`,
);
const weekShift = JSON.parse(
  await ev(`JSON.stringify((() => {
    const sub = (iso, days) => {
      const d = new Date(iso + 'T00:00:00Z');
      d.setUTCDate(d.getUTCDate() + days);
      return d.toISOString().split('T')[0];
    };
    const [ws, we] = rangeForTimeframe('week');
    document.getElementById('btn-week').click();
    shiftRange(-1);
    return {
      es: sub(ws, -7), ee: sub(we, -7),
      s: document.getElementById('custom-start').value,
      e: document.getElementById('custom-end').value,
    };
  })())`),
);
check(
  'shift arrows move week timeframe',
  weekShift.s === weekShift.es && weekShift.e === weekShift.ee,
  `${weekShift.s} → ${weekShift.e} (want ${weekShift.es} → ${weekShift.ee})`,
);
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 200));

// 9b. Brush-to-select on the calendar: pointerdown on the first practice day
//     and pointerup on the last practice day sets that date range in the
//     picker (and suppresses the click handler).
const brushDates = JSON.parse(
  await ev(`JSON.stringify((() => {
    const cells = JSON.parse(window.pianoteq.calendar_cells());
    const dateSet = new Set(window.DATA.records.map(r => r.d));
    const practice = cells.filter(c => dateSet.has(c.d));
    const a = practice[0], b = practice[practice.length - 1];
    if (!a || !b || a.d === b.d) return { error: 'need at least two practice dates in visible calendar' };
    const c = document.getElementById('calendarChart');
    const r = c.getBoundingClientRect();
    c.dispatchEvent(new PointerEvent('pointerdown', { clientX: r.left + a.x + a.w / 2, clientY: r.top + a.y + a.h / 2, bubbles: true }));
    window.dispatchEvent(new PointerEvent('pointerup', { clientX: r.left + b.x + b.w / 2, clientY: r.top + b.y + b.h / 2, bubbles: true }));
    return { start: a.d, end: b.d };
  })())`),
);
await new Promise((r) => setTimeout(r, 200));
const brushRange = JSON.parse(
  await ev(`JSON.stringify([document.getElementById('custom-start').value, document.getElementById('custom-end').value])`),
);
check(
  'calendar brush sets range',
  !brushDates.error && brushRange[0] === brushDates.start && brushRange[1] === brushDates.end,
  brushRange.join(' → '),
);
const brushCheck = JSON.parse(
  await ev(`JSON.stringify((() => {
    const s = document.getElementById('custom-start').value;
    const e = document.getElementById('custom-end').value;
    let expected = 0;
    for (const r of window.DATA.records) if (r.d >= s && r.d <= e) expected += r.secs;
    return { actual: Number(JSON.parse(window.pianoteq.metrics()).practice_time), expected };
  })())`),
);
check(
  'calendar brush filters charts',
  brushCheck.expected > 0 && brushCheck.actual === brushCheck.expected,
  `got=${brushCheck.actual} want=${brushCheck.expected}`,
);
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 200));

// 9b1. Drag highlight matches the filtered range: every cell whose date falls
//      between the brush start/end is highlighted (full columns), even when
//      the pointer only sweeps a short vertical span.
const calHi = JSON.parse(
  await ev(`(() => {
  const cells = JSON.parse(window.pianoteq.calendar_cells());
  const c = document.getElementById('calendarChart');
  const r = c.getBoundingClientRect();
  const dpr = window.devicePixelRatio || 1;
  const a = cells[40], b = cells[70];
  const getPix = (x, y) => document.querySelector('.cal-overlay')
    .getContext('2d').getImageData(Math.round(x * dpr), Math.round(y * dpr), 1, 1).data[3];
  c.dispatchEvent(new PointerEvent('pointerdown', { clientX: r.left + a.x + a.w / 2, clientY: r.top + a.y + a.h / 2, bubbles: true }));
  c.dispatchEvent(new PointerEvent('pointermove', { clientX: r.left + b.x + b.w / 2, clientY: r.top + b.y + b.h / 2, bubbles: true }));
  const lo = a.d < b.d ? a.d : b.d, hi = a.d < b.d ? b.d : a.d;
  const missed = [], extra = [];
  for (const cell of cells) {
    const px = getPix(cell.x + cell.w / 2, cell.y + cell.h / 2);
    const inRange = cell.d >= lo && cell.d <= hi;
    if (inRange && px === 0) missed.push(cell.d);
    if (!inRange && px > 0) extra.push(cell.d);
  }
  window.dispatchEvent(new PointerEvent('pointerup', { bubbles: true }));
  return JSON.stringify({ lo, hi, inRange: cells.filter((x) => x.d >= lo && x.d <= hi).length, missed, extra });
})()`),
);
check(
  'drag highlight covers every cell between dates',
  calHi.missed.length === 0 && calHi.extra.length === 0,
  `lo=${calHi.lo} hi=${calHi.hi} inRange=${calHi.inRange} missed=${calHi.missed.length} extra=${calHi.extra.length}`,
);
// 9b2. Calendar hover affordance: hovering a square lights the overlay.
await ev(`(() => {
  const c = document.getElementById('calendarChart');
  const r = c.getBoundingClientRect();
  c.dispatchEvent(new MouseEvent('mousemove', { clientX: r.left + r.width * 0.5, clientY: r.top + r.height * 0.28, bubbles: true }));
})()`);
await new Promise((r) => setTimeout(r, 80));
const overlayLit = await ev(`(() => {
  const o = document.querySelector('.cal-overlay');
  const ctx = o.getContext('2d');
  const d = ctx.getImageData(0, 0, o.width, o.height).data;
  let sum = 0;
  for (let i = 0; i < d.length; i += 4) sum += d[i] + d[i + 1] + d[i + 2];
  return sum / d.length * 4 / 255;
})()`);
check('calendar hover highlights a square', overlayLit > 0.0005, 'mean=' + overlayLit.toFixed(4));
await ev(`document.getElementById('calendarChart').dispatchEvent(new MouseEvent('mouseleave', { bubbles: true }))`);
await new Promise((r) => setTimeout(r, 60));

// 9c. Brush on the weekly trend: week-start to end-of-week range.
await ev(`(() => {
  const c = document.getElementById('weeklyChart');
  const r = c.getBoundingClientRect();
  c.dispatchEvent(new PointerEvent('pointerdown', { clientX: r.left + r.width * 0.2, clientY: r.top + r.height * 0.5, bubbles: true }));
  window.dispatchEvent(new PointerEvent('pointerup', { clientX: r.left + r.width * 0.8, clientY: r.top + r.height * 0.5, bubbles: true }));
})()`);
await new Promise((r) => setTimeout(r, 200));
const weekRange = JSON.parse(
  await ev(`JSON.stringify([document.getElementById('custom-start').value, document.getElementById('custom-end').value])`),
);
check(
  'weekly brush sets Monday→Sunday range',
  /^\d{4}-\d{2}-\d{2}$/.test(weekRange[0]) && /^\d{4}-\d{2}-\d{2}$/.test(weekRange[1]) && weekRange[0] < weekRange[1],
  weekRange.join(' → '),
);
const weekCheck = JSON.parse(
  await ev(`JSON.stringify((() => {
    const s = document.getElementById('custom-start').value;
    const e = document.getElementById('custom-end').value;
    let expected = 0;
    for (const r of window.DATA.records) if (r.d >= s && r.d <= e) expected += r.secs;
    return { actual: Number(JSON.parse(window.pianoteq.metrics()).practice_time), expected };
  })())`),
);
check(
  'weekly brush filters charts',
  weekCheck.expected > 0 && weekCheck.actual === weekCheck.expected,
  `got=${weekCheck.actual} want=${weekCheck.expected}`,
);
await ev(`document.getElementById('btn-all').click()`);

// 9d. Empty state: a future range with no practice shows the notice.
await ev(`(() => {
  document.getElementById('custom-start').value = '2030-01-01';
  document.getElementById('custom-end').value = '2030-01-31';
  applyRangeInputs();
})()`);
await new Promise((r) => setTimeout(r, 250));
check(
  'empty range shows notice',
  !(await ev(`document.getElementById('empty-notice').classList.contains('hidden')`)),
);
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 250));
check(
  'non-empty range hides notice',
  (await ev(`document.getElementById('empty-notice').classList.contains('hidden')`)),
);

// 9e. All-time hero-sub shows a friendly label, not raw epoch dates.
const heroSub = await ev(`document.getElementById('hero-sub').innerText`);
check('all-time hero-sub friendly', heroSub.includes('Full archive'), heroSub);

// 9f. The calendar range picker popup: open, click two dates, range applies.
await ev(`toggleRangePicker()`);
await new Promise((r) => setTimeout(r, 120));
const popupShown = await ev(`!document.getElementById('range-popup').classList.contains('hidden')`);
check('range picker popup opens', popupShown);
const cells = await ev(`JSON.stringify([...document.querySelectorAll('#popup-grid .popup-day:not(.popup-head)')].map(c => c.textContent))`);
check('range picker shows day cells', JSON.parse(cells).length >= 28, cells.slice(0, 40));
await ev(`(() => {
  const days = [...document.querySelectorAll('#popup-grid .popup-day:not(.popup-head)')];
  days[0].click();
  days[10].click();
})()`);
await new Promise((r) => setTimeout(r, 250));
const pickerRange = JSON.parse(
  await ev(`JSON.stringify([document.getElementById('custom-start').value, document.getElementById('custom-end').value])`),
);
check(
  'range picker sets a range',
  /^\d{4}-\d{2}-\d{2}$/.test(pickerRange[0]) && /^\d{4}-\d{2}-\d{2}$/.test(pickerRange[1]) && pickerRange[0] < pickerRange[1],
  pickerRange.join(' → '),
);
check('popup closes after picking', await ev(`document.getElementById('range-popup').classList.contains('hidden')`));
await ev(`document.getElementById('btn-all').click()`);
await new Promise((r) => setTimeout(r, 200));

// 10. Detail overlay: clicking a .fs-btn fills the tab (not native
// fullscreen), the canvas grows, hover still shows a tooltip, Esc closes it.
await ev(`document.querySelector('.fs-btn[data-fs="cumulativeChart"]').click()`);
await new Promise((r) => setTimeout(r, 300));
const ov = JSON.parse(
  await ev(`JSON.stringify((() => {
    const btn = document.querySelector('.fs-btn[data-fs="cumulativeChart"]');
    const card = btn.closest('.card');
    const c = document.getElementById('cumulativeChart');
    return {
      open: card.classList.contains('fs-open'),
      native: document.fullscreenElement !== null,
      w: c.clientWidth,
      h: c.clientHeight,
      fixed: getComputedStyle(card).position,
      z: getComputedStyle(card).zIndex,
    };
  })())`),
);
check('overlay opens on fs-btn', ov.open, JSON.stringify(ov));
check('overlay is not native fullscreen', !ov.native);
check('overlay card is fixed to viewport', ov.fixed === 'fixed' && ov.z === '900', JSON.stringify(ov));
check('overlay canvas grows', ov.w > 600 && ov.h > 320, `${ov.w}x${ov.h}`);

const ovTip = JSON.parse(
  await ev(`(() => {
    const c = document.getElementById('cumulativeChart');
    const r = c.getBoundingClientRect();
    c.dispatchEvent(new MouseEvent('mousemove', { clientX: r.left + 0.5 * r.width, clientY: r.top + 0.5 * r.height, bubbles: true }));
    const tip = document.getElementById('tooltip');
    return JSON.stringify({ display: tip.style.display, text: tip.innerText, z: getComputedStyle(tip).zIndex });
  })()`),
);
check('overlay hover shows tooltip', ovTip.display === 'block' && ovTip.text.includes('practice') && ovTip.text.includes('notes'), ovTip.text.replace(/\n/g, ' / '));
check('tooltip paints above overlay', ovTip.z === '9999', ovTip.z);

await ev(`document.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))`);
await new Promise((r) => setTimeout(r, 300));
const ovEsc = JSON.parse(
  await ev(`JSON.stringify({
    open: document.querySelector('.card.fs-open') !== null,
    h: document.getElementById('cumulativeChart').clientHeight,
  })`),
);
check('Esc closes overlay', !ovEsc.open, JSON.stringify(ovEsc));
check('canvas restored after close', ovEsc.h < 380, `h=${ovEsc.h}`);

// 11. No uncaught console exceptions.
check('no console errors', logs.length === 0, logs.slice(0, 3).join('; '));

await close();
console.log(failures.length ? `\n${failures.length} FAILED` : '\nAll checks passed');
process.exit(failures.length ? 1 : 0);
