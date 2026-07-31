#!/usr/bin/env node
// Dark mode test: the preference persists across a reload and the page (and
// its charts) render in the dark theme.
import { resolveTarget, launchAndConnect } from './helpers.mjs';

const port = Number(process.env.CDP_PORT || '9335');
const { ev, logs, close } = await launchAndConnect(resolveTarget(process.argv[2]), port);
const failures = [];
const check = (name, cond, detail = '') => {
  if (cond) console.log('PASS ' + name);
  else {
    failures.push(name);
    console.log('FAIL ' + name + (detail ? ' — ' + detail : ''));
  }
};

check('initial theme is light', (await ev(`document.documentElement.dataset.theme`)) === 'light');

await ev(`localStorage.setItem('pianoteq-theme', 'dark'); location.reload()`);
await new Promise((r) => setTimeout(r, 4000));

check('theme persists after reload', (await ev(`document.documentElement.dataset.theme`)) === 'dark');
check('toggle label flips to Light', (await ev(`document.getElementById('theme-toggle').innerText`)) === 'Light');
check('body dark bg', (await ev(`getComputedStyle(document.body).backgroundColor`)) === 'rgb(15, 23, 42)');
check('card dark bg', (await ev(`getComputedStyle(document.querySelector('.card')).backgroundColor`)) === 'rgb(30, 41, 59)');

const coverage = Number(
  await ev(`(() => {
    const c = document.getElementById('keyTrendChart');
    const d = c.getContext('2d').getImageData(0, 0, c.width, c.height).data;
    let sum = 0;
    for (let i = 0; i < d.length; i += 4) sum += d[i] + d[i + 1] + d[i + 2];
    return (sum / d.length * 4 / 255).toFixed(2);
  })()`),
);
check('keygrid renders in dark', coverage > 0.5, 'mean=' + coverage.toFixed(2));

check('no console errors', logs.length === 0, logs.slice(0, 3).join('; '));

close();
console.log(failures.length ? `\n${failures.length} FAILED` : '\nAll checks passed');
process.exit(failures.length ? 1 : 0);
