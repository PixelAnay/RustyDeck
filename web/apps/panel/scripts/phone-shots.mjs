// Headless check of the Android pairing screen in the built panel, with a fake shell bridge (no device involved).
// Run `pnpm build` first, then `node scripts/phone-shots.mjs`. One browser, GPU off, closed at the end.
// Screenshots (Graphite, 432x960 at 2.5) go to docs/spikes/img/.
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

const server = spawn(process.execPath, [resolve(here, '../node_modules/vite/bin/vite.js'), 'preview', '--port', '4795', '--strictPort'], { cwd: resolve(here, '..'), stdio: 'ignore' });
const log = [];
const check = (name, ok, extra = '') => { log.push(`${ok ? 'PASS' : 'FAIL'} ${name} ${extra}`); };

function fakeShell(initialPcs) {
  window.__pcs = initialPcs;
  window.__calls = [];
  window.RustyDeckNative = {
    connect() { setTimeout(() => window.__rdClose && window.__rdClose(), 150); }, send() {}, close() {},
    pcs: () => JSON.stringify(window.__pcs),
    selectPc(id) { window.__calls.push(['select', id]); window.__pcs = window.__pcs.map((p) => ({ ...p, current: p.id === id })); return true; },
    pairFromLink(link) {
      window.__calls.push(['pair', link]);
      setTimeout(() => window.rustydeck && window.rustydeck.onPair('pairing', ''), 0);
      setTimeout(() => window.rustydeck && window.rustydeck.onPair('failed', 'UNREACHABLE'), 300);
      return true;
    },
    startQrScan: () => false,
    addPcHost(id, host) { window.__calls.push(['host', id, host]); window.__pcs = window.__pcs.map((p) => (p.id === id ? { ...p, hosts: [...p.hosts, host] } : p)); return true; },
    forgetPc(id) { window.__calls.push(['forget', id]); window.__pcs = window.__pcs.filter((p) => p.id !== id); return true; }
  };
}

let browser;
try {
  await new Promise((r) => setTimeout(r, 2500));
  browser = await chromium.launch({ args: ['--disable-gpu', '--disable-gpu-compositing'] });
  const PCS = [
    { id: 'a', name: 'DESKTOP-ANAY', current: true, checkCode: 'AB12 CD34', hosts: ['192.168.1.20', 'desktop-anay.local'] },
    { id: 'b', name: 'Studio PC', current: false, checkCode: 'EF56 GH78', hosts: ['10.0.0.7'] }
  ];
  for (const scenario of ['empty', 'list']) {
    const ctx = await browser.newContext({ viewport: { width: 432, height: 960 }, deviceScaleFactor: 2.5, hasTouch: true });
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    page.on('console', (m) => m.type() === 'error' && errors.push(m.text()));
    await page.addInitScript(fakeShell, scenario === 'empty' ? [] : PCS);
    await page.goto('http://localhost:4795/');
    if (scenario === 'list') await page.click('.banner button'); // offline banner "PCs"
    await page.waitForSelector('#pair-link', { timeout: 10000 });
    const geo = () => page.evaluate(() => {
      const vw = document.documentElement.clientWidth;
      const over = [...document.querySelectorAll('.phone *')].filter((e) => e.getBoundingClientRect().right > vw + 1).length;
      const small = [...document.querySelectorAll('.phone button, .phone input, .phone textarea')].filter((e) => { const r = e.getBoundingClientRect(); return r.height > 0 && r.height < 44; }).length;
      return { over, small, hScroll: document.documentElement.scrollWidth > vw };
    });
    let g = await geo();
    check(`${scenario}: no overflow, 44px targets`, g.over === 0 && !g.hScroll && g.small === 0, JSON.stringify(g));
    await page.screenshot({ path: resolve(out, `phone-pairing-${scenario}.png`) });

    await page.fill('#pair-link', 'Open this on your phone: rustydeck://pair?host=1.2.3.4&code=ABCD');
    await page.click('button[type=submit]');
    await page.waitForSelector('.error', { timeout: 5000 });
    const sent = await page.evaluate(() => window.__calls.find((c) => c[0] === 'pair')?.[1]);
    check(`${scenario}: pasted message reduced to the link`, sent === 'rustydeck://pair?host=1.2.3.4&code=ABCD', String(sent));
    check(`${scenario}: failure shows reason and next step`, (await page.textContent('.error')).includes('could not reach'));
    await page.screenshot({ path: resolve(out, `phone-pairing-${scenario}-failed.png`) });

    if (scenario === 'list') {
      await page.click('text=Add address >> nth=0');
      await page.fill('input[id^=host-]', 'http://pc/x');
      await page.keyboard.press('Enter');
      check('host: scheme rejected inline', (await page.textContent('[id^=host-err]')).includes('http://'));
      await page.screenshot({ path: resolve(out, 'phone-pairing-host-error.png') });
      await page.fill('input[id^=host-]', 'desk.local');
      await page.keyboard.press('Enter');
      check('host: valid host saved', await page.evaluate(() => window.__calls.some((c) => c[0] === 'host' && c[2] === 'desk.local')));
      await page.click('text=Use this PC');
      check('switch: marker moves', await page.evaluate(() => window.__pcs.find((p) => p.id === 'b').current));
      await page.click('text=Forget >> nth=0');
      await page.screenshot({ path: resolve(out, 'phone-pairing-forget.png') });
      check('forget: asks first', await page.evaluate(() => !window.__calls.some((c) => c[0] === 'forget')));
      await page.keyboard.press('Escape');
      check('forget: Escape cancels', await page.evaluate(() => !window.__calls.some((c) => c[0] === 'forget')));
      await page.click('text=Forget >> nth=0');
      await page.click('text=Forget this PC');
      check('forget: confirm calls bridge', await page.evaluate(() => window.__calls.some((c) => c[0] === 'forget')));
    }
    check(`${scenario}: no console errors`, errors.length === 0, errors.join(' | '));
    await ctx.close();
  }
} finally {
  await browser?.close();
  server.kill();
}
console.log(log.join('\n'));
if (log.some((l) => l.startsWith('FAIL'))) process.exitCode = 1;
