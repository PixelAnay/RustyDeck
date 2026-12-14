// Headless click-through of the browser pairing screen against the built panel. Run `pnpm build` first.
// Uses fake /healthz and /pair/claim replies (the preview server has neither), one browser, one context at a time.
import { spawn } from 'node:child_process';
import { createRequire } from 'node:module';
import { fileURLToPath } from 'node:url';
import { dirname, resolve } from 'node:path';

const here = dirname(fileURLToPath(import.meta.url));
const require = createRequire(resolve(here, '../../editor/package.json'));
const { chromium } = require('@playwright/test');

const server = spawn(process.execPath, [resolve(here, '../node_modules/vite/bin/vite.js'), 'preview', '--port', '4794', '--strictPort'], { cwd: resolve(here, '..'), stdio: 'ignore' });
const log = [];
const check = (name, ok, extra = '') => { log.push(`${ok ? 'PASS' : 'FAIL'} ${name} ${extra}`); };
let browser;
try {
  await new Promise((r) => setTimeout(r, 2500));
  browser = await chromium.launch({ args: ['--disable-gpu', '--disable-gpu-compositing'] });
  for (const size of [{ w: 360, h: 640 }, { w: 800, h: 600 }, { w: 640, h: 300 }]) {
    const ctx = await browser.newContext({ viewport: { width: size.w, height: size.h }, hasTouch: true });
    const page = await ctx.newPage();
    const errors = [];
    page.on('pageerror', (e) => errors.push(String(e)));
    let claims = 0;
    await page.route('**/healthz', (r) => r.fulfill({ status: 200, body: 'ok' }));
    await page.route('**/pair/claim', async (r) => {
      claims++;
      const body = JSON.parse(r.request().postData() ?? '{}');
      if (body.code === 'ABCDEFGH' && body.kind === 'browser') return r.fulfill({ status: 200, contentType: 'application/json', body: JSON.stringify({ deviceId: 'd_1', kind: 'browser', name: 'TEST-PC', checkCode: 'AB12 CD34' }) });
      if (body.code === 'LOCKEDXX') return r.fulfill({ status: 429, headers: { 'Retry-After': '3' }, contentType: 'application/json', body: JSON.stringify({ error: { code: 'locked', message: 'x' } }) });
      return r.fulfill({ status: 403, contentType: 'application/json', body: JSON.stringify({ error: { code: 'invalid_code', message: 'x' } }) });
    });
    await page.goto('http://localhost:4794/');
    await page.waitForSelector('#pair-code', { timeout: 10000 });
    const tag = `${size.w}x${size.h}`;
    check(`${tag} pairing screen after refused socket`, true);
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth > document.documentElement.clientWidth);
    check(`${tag} no horizontal overflow`, !overflow);
    const btn = page.locator('button[type="submit"]');
    check(`${tag} submit disabled when empty`, await btn.isDisabled());
    const h = await btn.boundingBox();
    check(`${tag} button at least 44px tall`, h !== null && h.height >= 44, String(h?.height));
    await page.fill('#pair-code', '');
    await page.type('#pair-code', 'wxyz1234');
    check(`${tag} auto-format`, (await page.inputValue('#pair-code')) === 'WXYZ-1234');
    await btn.click();
    await page.waitForSelector('[role="alert"]');
    check(`${tag} invalid_code message`, (await page.textContent('[role="alert"]')).includes('That code did not work'));
    await page.fill('#pair-code', 'abcd-efgh');
    check(`${tag} paste with dash and lowercase`, (await page.inputValue('#pair-code')) === 'ABCD-EFGH');
    await page.keyboard.press('Enter');
    await page.waitForSelector('text=Paired with TEST-PC');
    check(`${tag} success shows check code`, (await page.textContent('main')).includes('AB12 CD34'));
    await page.getByRole('button', { name: 'Open the panel' }).focus();
    check(`${tag} no console errors`, errors.length === 0, errors.join(';'));
    await ctx.close();
  }
} finally {
  await browser?.close();
  server.kill();
}
console.log(log.join('\n'));
if (log.some((l) => l.startsWith('FAIL'))) process.exit(1);
