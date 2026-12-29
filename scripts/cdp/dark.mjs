#!/usr/bin/env node
// Dark mode test: dark is the default; the preference persists across a reload
// and toggling to light works. The page (and its charts) render in the theme.
import { resolveTarget, launchAndConnect } from './helpers.mjs';

const port = Number(process.env.CDP_PORT || '9335');
const { ev, logs, close, waitReady } = await launchAndConnect(resolveTarget(process.argv[2]), port);
const failures = [];
const check = (name, cond, detail = '') => {
  if (cond) console.log('PASS ' + name);
  else {
    failures.push(name);
    console.log('FAIL ' + name + (detail ? ' — ' + detail : ''));
  }
};

check('default theme is dark', (await ev(`document.documentElement.dataset.theme`)) === 'dark');

// Toggle to light, then reload: the light choice must persist.
await ev(`document.getElementById('theme-toggle').click()`);
await new Promise((r) => setTimeout(r, 300));
check('toggle flips to light', (await ev(`document.documentElement.dataset.theme`)) === 'light');
check('toggle label flips to Dark', (await ev(`document.getElementById('theme-toggle').innerText`)) === 'Dark');

await ev(`window.__pianoteqReloadSentinel = 1`);
try {
  await ev(`location.reload()`);
} catch {
  /* the navigation may drop the Runtime.evaluate reply */
}
await waitReady(`!!(window.pianoteq && window.pianoteq.ready && !window.__pianoteqReloadSentinel)`);
check('light persists after reload', (await ev(`document.documentElement.dataset.theme`)) === 'light');
check('body light bg', (await ev(`getComputedStyle(document.body).backgroundColor`)) === 'rgb(244, 245, 247)');
check('card light bg', (await ev(`getComputedStyle(document.querySelector('.card')).backgroundColor`)) === 'rgb(255, 255, 255)');

// Back to dark (default) and confirm dark palette + chart rendering.
await ev(`document.getElementById('theme-toggle').click()`);
await new Promise((r) => setTimeout(r, 300));
check('dark bg', (await ev(`getComputedStyle(document.body).backgroundColor`)) === 'rgb(11, 18, 32)');
check('card dark bg', (await ev(`getComputedStyle(document.querySelector('.card')).backgroundColor`)) === 'rgb(21, 30, 49)');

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

await close();
console.log(failures.length ? `\n${failures.length} FAILED` : '\nAll checks passed');
process.exit(failures.length ? 1 : 0);
