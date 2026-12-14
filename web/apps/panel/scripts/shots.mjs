// Visual and geometry check of the built panel at the sizes that matter. Run `pnpm build` first, then `pnpm shots`.
// Uses the Playwright that the editor app already installs. Screenshots go to docs/spikes/img/.
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { mkdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const require = createRequire(resolve(here, '../../editor/package.json'));
const { chromium } = require('@playwright/test');
const out = resolve(here, '../../../../docs/spikes/img');
mkdirSync(out, { recursive: true });

const sizes = [
  { name: 'phone-1080x2400', w: 432, h: 960, dpr: 2.5 },
  { name: 'phone-720x1280', w: 360, h: 640, dpr: 2 },
  { name: 'phone-landscape-2400x1080', w: 960, h: 432, dpr: 2.5 },
  { name: 'tablet-10in-portrait', w: 800, h: 1280, dpr: 1.5 },
  { name: 'tablet-10in-landscape', w: 1280, h: 800, dpr: 1.5 }
];

const server = spawn(process.execPath, [resolve(here, '../node_modules/vite/bin/vite.js'), 'preview', '--port', '4793', '--strictPort'], { cwd: resolve(here, '..'), stdio: 'ignore' });
const failures = [];
try {
  await new Promise((r) => setTimeout(r, 2500));
  const browser = await chromium.launch({ args: ['--disable-gpu', '--disable-gpu-compositing'] });
  for (const s of sizes) {
    const ctx = await browser.newContext({ viewport: { width: s.w, height: s.h }, deviceScaleFactor: s.dpr, hasTouch: true });
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
    await page.goto('http://localhost:4793/?demo');
    await page.waitForSelector('[data-testid="page-scroll"] .slot', { timeout: 10000 });
    await page.waitForTimeout(1200);
    const geo = await page.evaluate(() => {
      const cur = document.querySelector('.page.current');
      const scroll = cur.querySelector('[data-testid="page-scroll"]');
      const grid = cur.querySelector('.grid');
      const slots = [...cur.querySelectorAll('.slot')].map((e) => e.getBoundingClientRect());
      const vw = document.documentElement.clientWidth;
      const maxRight = Math.max(...slots.map((r) => r.right));
      const clipped = [...cur.querySelectorAll('.frame')].filter((f) => f.scrollHeight > f.clientHeight + 1 || f.scrollWidth > f.clientWidth + 1).map((f) => f.textContent.trim().slice(0, 20));
      const label = [...cur.querySelectorAll('.w-label')].find((l) => l.textContent === 'Media');
      const btn = label?.parentElement?.querySelector('.btn');
      return {
        vw, maxRight, rows: grid.dataset.rows, slots: slots.length,
        hScroll: document.documentElement.scrollWidth > vw,
        scrolls: scroll.scrollHeight > scroll.clientHeight + 1,
        clipped,
        labelOk: label && btn ? label.getBoundingClientRect().bottom <= btn.getBoundingClientRect().top + 1 && label.scrollHeight <= label.clientHeight + 1 : null,
        minTap: Math.min(...[...cur.querySelectorAll('button, input[type=range]')].map((b) => Math.min(b.getBoundingClientRect().width, b.getBoundingClientRect().height)).filter((n) => n > 0))
      };
    });
    await page.screenshot({ path: resolve(out, `panel-${s.name}.png`) });
    // Scroll to the end: the last widget must be reachable and unclipped.
    await page.evaluate(() => { const e = document.querySelector('.page.current [data-testid="page-scroll"]'); e.scrollTop = e.scrollHeight; });
    await page.waitForTimeout(200);
    if (geo.scrolls) await page.screenshot({ path: resolve(out, `panel-${s.name}-end.png`) });
    const portrait = s.h > s.w;
    const check = (ok, msg) => { if (!ok) failures.push(`${s.name}: ${msg}`); };
    check(!geo.hScroll, 'horizontal overflow');
    check(geo.slots === 8, `expected 8 widgets, found ${geo.slots}`);
    check(!portrait || geo.maxRight >= geo.vw - 12, `portrait grid ends at ${geo.maxRight} of ${geo.vw}`);
    check(geo.clipped.length === 0, `clipped widgets: ${geo.clipped.join(', ')}`);
    check(geo.labelOk !== false, 'Media title is covered by its buttons');
    check(errors.length === 0, `console errors: ${errors.join(' | ')}`);
    console.log(s.name, JSON.stringify(geo));
    await ctx.close();
  }
  await browser.close();
} finally {
  server.kill();
}
if (failures.length) {
  console.error('FAILED\n' + failures.join('\n'));
  process.exit(1);
}
console.log('all geometry checks passed');
