import { expect, test, type Page, type WebSocketRoute } from '@playwright/test';

// The Devices screen against a mock agent that follows docs/pairing-api.md: HTTP through page.route, the hub
// WebSocket through routeWebSocket. The built editor is real; only the agent is replaced.

interface Dev {
  id: string;
  name: string;
  kind: 'android' | 'browser';
  created: number;
  lastSeen: number | null;
  blocked: boolean;
  layoutProfile: string | null;
  online: boolean;
  info: Record<string, string>;
}

interface Wifi {
  enabled: boolean;
  running: boolean;
  port: number;
  fingerprint: string;
  checkCode: string;
  browserPanel: boolean;
  hosts: string[];
  allowedHosts: string[];
  error: string | null;
}

interface Mock {
  devices: Dev[];
  wifi: Wifi;
  calls: string[];
  /** The pairing the editor started, or null. */
  pairing: { kind: 'android' | 'browser'; code: string; expiresAt: number; result: Record<string, string> | null } | null;
  failList: boolean;
  /** The hub stays silent about devices.paired, so only the HTTP list can fill the screen. */
  hubSilent: boolean;
  wifiReply: { status: number; body: unknown } | null;
  claim: (name: string) => void;
  expire: () => void;
  publish: () => void;
}

const json = (status: number, body: unknown) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });
const FP = '3f9a1c7e5b2d4a60918c7e5d3b1f0a2c4e6d8b0a1c3e5f7092b4d6f8a0c2e4a6';

const dev = (over: Partial<Dev> = {}): Dev => ({
  id: 'd_000000000001',
  name: 'Pixel 7',
  kind: 'android',
  created: Date.now() - 86_400_000,
  lastSeen: Date.now() - 120_000,
  blocked: false,
  layoutProfile: null,
  online: false,
  info: { model: 'Pixel 7', os: '15', app: '0.1.0' },
  ...over
});

async function mockAgent(page: Page, seed: Dev[] = []): Promise<Mock> {
  const sockets: WebSocketRoute[] = [];
  let rev = 1;
  let count = seed.length;
  const m: Mock = {
    devices: seed,
    wifi: {
      enabled: false, running: false, port: 47601, fingerprint: FP, checkCode: 'AB12 CD34',
      browserPanel: false, hosts: ['192.168.1.5'], allowedHosts: [], error: null
    },
    calls: [],
    pairing: null,
    failList: false,
    hubSilent: false,
    wifiReply: null,
    publish: () => {
      rev += 1;
      for (const s of sockets) s.send(JSON.stringify({ t: 'snap', topic: 'devices.paired', rev, data: m.devices }));
    },
    claim: (name) => {
      if (!m.pairing) return;
      count += 1;
      const d = dev({ id: `d_${String(count).padStart(12, '0')}`, name, kind: m.pairing.kind, online: true, lastSeen: Date.now() });
      m.devices = [...m.devices, d];
      m.pairing.result = { state: 'claimed', deviceId: d.id, name };
      m.publish();
    },
    expire: () => {
      if (m.pairing) m.pairing.expiresAt = Date.now() - 1;
    }
  };

  const status = () => {
    const p = m.pairing;
    if (!p) return { active: false, kind: null, code: null, expiresInSecs: 0, attemptsLeft: 0, expired: false, result: null };
    const left = Math.max(0, p.expiresAt - Date.now());
    return {
      active: p.result === null && left > 0, kind: p.kind, code: p.code, expiresInSecs: Math.ceil(left / 1000),
      attemptsLeft: 10, expired: p.result === null && left === 0, result: p.result
    };
  };

  await page.routeWebSocket('**/ws', (ws) => {
    sockets.push(ws);
    ws.onMessage((raw) => {
      const msg = JSON.parse(String(raw)) as { t: string; topics?: Array<{ topic: string }> };
      if (msg.t !== 'sub') return;
      for (const { topic } of msg.topics ?? []) {
        if (topic === 'devices.paired' && !m.hubSilent) ws.send(JSON.stringify({ t: 'snap', topic, rev, data: m.devices }));
        if (topic === 'devices.usb') ws.send(JSON.stringify({ t: 'snap', topic, rev: 1, data: [] }));
      }
    });
  });

  await page.route('**/api/**', async (route) => {
    const req = route.request();
    const method = req.method();
    const path = new URL(req.url()).pathname.replace(/^.*\/api/, '/api');
    if (path === '/api/session') {
      return route.fulfill(method === 'POST' ? json(204, {}) : json(200, { authenticated: true, agentVersion: 'test', demo: false }));
    }
    if (path === '/api/config/settings') return route.fulfill(json(200, { revision: 'r1', data: { schema: 1, onboarded: true } }));
    if (path === '/api/config/layouts/default') return route.fulfill(json(200, { revision: 'r1', data: { schema: 1, home: 'home', grid: { cols: 12, rows: 6 }, pages: [{ id: 'home', title: 'Home', widgets: [] }] } }));
    m.calls.push(`${method} ${path}`);
    const body = (): Record<string, unknown> => (req.postDataJSON() ?? {}) as Record<string, unknown>;

    if (path === '/api/devices' && method === 'GET') {
      return route.fulfill(m.failList ? json(503, { error: 'service missing' }) : json(200, m.devices));
    }
    const dm = /^\/api\/devices\/([^/]+)\/(\w+)$/.exec(path);
    if (dm && method === 'POST') {
      const [, id, action] = dm;
      const target = m.devices.find((d) => d.id === id);
      if (!target) return route.fulfill(json(404, { error: 'unknown device' }));
      if (action === 'revoke') {
        m.devices = m.devices.filter((d) => d.id !== id);
        m.publish();
        return route.fulfill({ status: 204 });
      }
      if (action === 'rename') target.name = String(body().name);
      if (action === 'block') {
        target.blocked = body().blocked !== false;
        if (target.blocked) target.online = false;
      }
      if (action === 'layout') target.layoutProfile = (body().profile as string | null) ?? null;
      m.publish();
      return route.fulfill(json(200, target));
    }
    if (path === '/api/pairing/start') {
      const kind = (body().kind ?? 'android') as 'android' | 'browser';
      const code = m.pairing === null ? 'ABCD-EFGH' : 'JKMN-PQRS';
      m.pairing = { kind, code, expiresAt: Date.now() + 300_000, result: null };
      m.wifi = { ...m.wifi, enabled: true, running: true };
      const link = `rustydeck://pair?v=1&name=MY-PC&fp=${FP}&port=47601&hosts=192.168.1.5&code=${code.replace('-', '')}`;
      return route.fulfill(json(200, {
        kind, code, expiresAt: m.pairing.expiresAt, expiresInSecs: 300, attempts: 10, checkCode: 'AB12 CD34', fingerprint: FP,
        port: 47601, hosts: ['192.168.1.5'], name: 'MY-PC', qr: kind === 'android' ? link : '',
        link: kind === 'android' ? link : '', url: kind === 'browser' ? 'https://192.168.1.5:47601/panel/' : null
      }));
    }
    if (path === '/api/pairing/status') return route.fulfill(json(200, status()));
    if (path === '/api/pairing/cancel') {
      if (m.pairing && m.pairing.result === null) m.pairing.result = { state: 'cancelled' };
      return route.fulfill(json(200, status()));
    }
    if (path === '/api/wifi' && method === 'GET') return route.fulfill(json(200, m.wifi));
    if (path === '/api/wifi' && method === 'POST') {
      if (m.wifiReply) return route.fulfill(json(m.wifiReply.status, m.wifiReply.body));
      const b = body();
      if (typeof b.enabled === 'boolean') m.wifi = { ...m.wifi, enabled: b.enabled, running: b.enabled };
      if (typeof b.browserPanel === 'boolean') m.wifi.browserPanel = b.browserPanel;
      if (Array.isArray(b.allowedHosts)) m.wifi.allowedHosts = b.allowedHosts as string[];
      return route.fulfill(json(200, m.wifi));
    }
    return route.fulfill(json(404, { error: 'not found' }));
  });
  return m;
}

function watchConsole(page: Page): string[] {
  const errors: string[] = [];
  page.on('console', (msg) => {
    if (msg.type() === 'error') errors.push(msg.text());
  });
  page.on('pageerror', (e) => errors.push(e.message));
  return errors;
}

const dialog = (page: Page) => page.getByRole('dialog');
const rowOf = (page: Page, name: string) => page.getByRole('listitem').filter({ has: page.getByRole('heading', { name, exact: true }) });

test('pairing a phone shows the code, QR code and check code, then the claim completes it', async ({ page, context }) => {
  await context.grantPermissions(['clipboard-read', 'clipboard-write']);
  const errors = watchConsole(page);
  const agent = await mockAgent(page);
  await page.goto('/#/devices');
  await expect(page.getByText('No paired devices yet')).toBeVisible();
  await expect(page.getByTestId('wifi-state')).toContainText('Off.');

  await page.getByRole('button', { name: 'Pair a phone' }).click();
  const d = dialog(page);
  await expect(d.getByRole('heading', { name: 'Pair a phone' })).toBeVisible();
  await expect(d.getByTestId('pair-code')).toHaveText('ABCD-EFGH');
  await expect(d.getByTestId('pair-check')).toHaveText('AB12 CD34');
  await expect(d.getByText('It must match this one')).toBeVisible();
  const qr = d.getByRole('img', { name: 'Pairing QR code' });
  await expect(qr).toBeVisible();
  await expect(qr.locator('path')).toHaveAttribute('d', /^M\d+ \d+h1v1h-1z/);
  await expect(d.getByLabel('Pairing link')).toHaveValue(/^rustydeck:\/\/pair\?v=1&name=MY-PC&fp=3f9a.*code=ABCDEFGH$/);
  await expect(d.getByTestId('pair-countdown')).toHaveText(/^Expires in [45]:\d\d$/);

  // Starting a pairing turns Wi-Fi on, and the Wi-Fi section follows.
  await expect(page.getByTestId('wifi-state')).toContainText('Listening on 192.168.1.5:47601');

  await d.getByRole('button', { name: 'Copy' }).click();
  await expect(d.getByText('Copied')).toBeVisible();

  agent.claim('Pixel 7');
  await expect(d.getByText('Phone paired: Pixel 7')).toBeVisible();
  await d.getByRole('button', { name: 'Done' }).click();
  await expect(d).toHaveCount(0);
  await expect(rowOf(page, 'Pixel 7')).toBeVisible();
  await expect(rowOf(page, 'Pixel 7').getByTestId('device-status')).toHaveText('Online');
  expect(errors).toEqual([]);
});

test('pairing a browser shows the address to open and the code to type', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/devices');
  await page.getByRole('button', { name: 'Pair a browser' }).click();
  const d = dialog(page);
  await expect(d.getByRole('heading', { name: 'Pair a browser' })).toBeVisible();
  await expect(d.getByLabel('Address to open')).toHaveValue('https://192.168.1.5:47601/panel/');
  await expect(d.getByTestId('pair-code')).toHaveText('ABCD-EFGH');
  await expect(d.getByRole('img', { name: 'Pairing QR code' })).toHaveCount(0);
  expect(agent.pairing?.kind).toBe('browser');
  agent.claim('Desk browser');
  await expect(d.getByText('Browser paired: Desk browser')).toBeVisible();
});

test('Cancel and Escape withdraw the code before the dialog closes', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/devices');
  await page.getByRole('button', { name: 'Pair a phone' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toBeVisible();
  await dialog(page).getByRole('button', { name: 'Cancel pairing' }).click();
  await expect(dialog(page)).toHaveCount(0);
  expect(agent.calls).toContain('POST /api/pairing/cancel');
  expect(agent.pairing?.result).toEqual({ state: 'cancelled' });
  await expect(page.getByRole('button', { name: 'Pair a phone' })).toBeFocused();

  agent.calls.length = 0;
  await page.getByRole('button', { name: 'Pair a phone' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toBeVisible();
  await page.keyboard.press('Escape');
  await expect(dialog(page)).toHaveCount(0);
  expect(agent.calls).toContain('POST /api/pairing/cancel');
});

test('an expired code says so and a new code can be started', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/devices');
  await page.getByRole('button', { name: 'Pair a phone' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toHaveText('ABCD-EFGH');
  agent.expire();
  await expect(dialog(page).getByText('The code expired')).toBeVisible();
  await dialog(page).getByRole('button', { name: 'Start a new code' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toHaveText('JKMN-PQRS');
});

test('a cancelled pairing and too many wrong codes end with a retry action', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/devices');
  await page.getByRole('button', { name: 'Pair a phone' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toBeVisible();
  agent.pairing!.result = { state: 'tooManyAttempts' };
  await expect(dialog(page).getByText('Too many wrong codes')).toBeVisible();
  await expect(dialog(page).getByRole('button', { name: 'Start a new code' })).toBeVisible();
  await dialog(page).getByRole('button', { name: 'Start a new code' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toBeVisible();
  agent.pairing!.result = { state: 'cancelled' };
  await expect(dialog(page).getByText('Pairing cancelled')).toBeVisible();
  await dialog(page).getByRole('button', { name: 'Close' }).click();
  await expect(dialog(page)).toHaveCount(0);
});

test('rename inline: invalid names are refused, Escape cancels, Save stores', async ({ page }) => {
  const agent = await mockAgent(page, [dev()]);
  await page.goto('/#/devices');
  const row = rowOf(page, 'Pixel 7');
  await expect(row.getByTestId('device-status')).toHaveText('Offline');
  await expect(row).toContainText('Last seen 2 min ago');
  await expect(row).toContainText('Android phone');

  await row.getByRole('button', { name: 'Rename' }).click();
  const field = page.getByLabel('Name of Pixel 7');
  await field.fill('   ');
  await page.getByRole('button', { name: 'Save name' }).click();
  await expect(page.getByText('Enter a name of 1 to 40 characters.')).toBeVisible();
  expect(agent.calls.filter((c) => c.endsWith('/rename'))).toEqual([]);

  await field.press('Escape');
  await expect(field).toHaveCount(0);
  await expect(row.getByRole('button', { name: 'Rename' })).toBeFocused();

  await row.getByRole('button', { name: 'Rename' }).click();
  await page.getByLabel('Name of Pixel 7').fill('Kitchen tablet');
  await page.getByLabel('Name of Pixel 7').press('Enter');
  await expect(rowOf(page, 'Kitchen tablet')).toBeVisible();
  expect(agent.devices[0]?.name).toBe('Kitchen tablet');
});

test('block and unblock change the word, not just a color', async ({ page }) => {
  const agent = await mockAgent(page, [dev({ online: true })]);
  await page.goto('/#/devices');
  const row = rowOf(page, 'Pixel 7');
  await expect(row.getByTestId('device-status')).toHaveText('Online');
  await row.getByRole('button', { name: 'Block' }).click();
  await expect(row.getByTestId('device-status')).toHaveText('Blocked');
  expect(agent.devices[0]?.blocked).toBe(true);
  await row.getByRole('button', { name: 'Unblock' }).click();
  await expect(row.getByRole('button', { name: 'Block' })).toBeVisible();
  expect(agent.devices[0]?.blocked).toBe(false);
});

test('revoke asks first, explains the consequence, and removes the device only after the confirm', async ({ page }) => {
  const agent = await mockAgent(page, [dev(), dev({ id: 'd_000000000002', name: 'Desk browser', kind: 'browser', info: {} })]);
  await page.goto('/#/devices');
  const row = rowOf(page, 'Pixel 7');
  await row.getByRole('button', { name: 'Revoke' }).click();
  await expect(row.getByText('Revoke Pixel 7?')).toBeVisible();
  await expect(row.getByText('it has to be paired again with a new code')).toBeVisible();
  expect(agent.devices).toHaveLength(2);

  await row.getByRole('button', { name: 'Keep it' }).click();
  await expect(row.getByRole('button', { name: 'Revoke' })).toBeFocused();
  expect(agent.calls.filter((c) => c.endsWith('/revoke'))).toEqual([]);

  await row.getByRole('button', { name: 'Revoke' }).click();
  await row.getByRole('button', { name: 'Revoke Pixel 7' }).click();
  await expect(rowOf(page, 'Pixel 7')).toHaveCount(0);
  await expect(rowOf(page, 'Desk browser')).toBeVisible();
  expect(agent.devices.map((d) => d.name)).toEqual(['Desk browser']);
});

test('layout profile: pick an existing one, make a new one, go back to the default', async ({ page }) => {
  const agent = await mockAgent(page, [dev(), dev({ id: 'd_000000000002', name: 'Desk browser', kind: 'browser', layoutProfile: 'night', info: {} })]);
  await page.goto('/#/devices');
  const row = rowOf(page, 'Pixel 7');
  const select = row.getByLabel('Layout profile');
  await expect(select).toHaveValue('');
  await select.selectOption('night');
  await expect.poll(() => agent.devices[0]?.layoutProfile).toBe('night');

  await select.selectOption({ label: 'New profile name' });
  await row.getByLabel('Profile name').fill('Bad Name');
  await row.getByRole('button', { name: 'Set profile' }).click();
  await expect(row.getByText('Use lowercase letters, digits, dash or underscore (1 to 64).')).toBeVisible();
  await row.getByLabel('Profile name').fill('kitchen');
  await row.getByRole('button', { name: 'Set profile' }).click();
  await expect.poll(() => agent.devices[0]?.layoutProfile).toBe('kitchen');
  await expect(select).toHaveValue('kitchen');

  await select.selectOption('');
  await expect.poll(() => agent.devices[0]?.layoutProfile).toBeNull();
});

test('Wi-Fi: the switch, the browser panel, the allowed hosts and a port conflict', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/devices');
  const wifi = page.getByRole('switch', { name: /Wi-Fi connection/ });
  const panel = page.getByRole('switch', { name: /Browser panel/ });
  await expect(wifi).not.toBeChecked();
  await expect(page.getByTestId('wifi-check')).toHaveText('AB12 CD34');

  await wifi.check();
  await expect(page.getByTestId('wifi-state')).toContainText('Listening on 192.168.1.5:47601');
  expect(agent.wifi.enabled).toBe(true);
  await panel.check();
  expect(agent.wifi.browserPanel).toBe(true);

  await page.getByLabel('Host name or address').fill('https://pc.local');
  await page.getByRole('button', { name: 'Add host' }).click();
  await expect(page.getByText('Enter a host name or address without spaces, a scheme or a port.')).toBeVisible();
  await page.getByLabel('Host name or address').fill('My-PC.local');
  await page.getByRole('button', { name: 'Add host' }).click();
  await expect(page.getByText('my-pc.local', { exact: true })).toBeVisible();
  await page.getByLabel('Host name or address').fill('my-pc.local');
  await page.getByRole('button', { name: 'Add host' }).click();
  await expect(page.getByText('That host is already in the list.')).toBeVisible();
  expect(agent.wifi.allowedHosts).toEqual(['my-pc.local']);
  await page.getByRole('button', { name: 'Remove my-pc.local' }).click();
  await expect(page.getByText('No extra names.')).toBeVisible();

  await wifi.uncheck();
  await expect(page.getByTestId('wifi-state')).toContainText('Off.');

  // The agent cannot bind the port: the switch stays off and the reason says what to do.
  agent.wifiReply = { status: 409, body: { error: 'port 47601 is in use' } };
  await wifi.check();
  await expect(page.getByRole('alert').filter({ hasText: 'already used by another program' })).toBeVisible();
  await expect(wifi).not.toBeChecked();
});

test('a listener that failed to start shows the agent error', async ({ page }) => {
  const agent = await mockAgent(page);
  agent.wifi = { ...agent.wifi, enabled: true, running: false, error: 'address already in use' };
  await page.goto('/#/devices');
  await expect(page.getByTestId('wifi-state')).toHaveText('Wi-Fi is on but could not start: address already in use');
});

test('an unreadable device list shows the reason and recovers on retry', async ({ page }) => {
  const agent = await mockAgent(page, [dev()]);
  agent.failList = true;
  agent.hubSilent = true;
  await page.goto('/#/devices');
  await expect(page.getByRole('alert').filter({ hasText: 'Could not load the paired devices.' })).toBeVisible();
  agent.failList = false;
  await page.getByRole('button', { name: 'Try again' }).first().click();
  await expect(rowOf(page, 'Pixel 7')).toBeVisible();
});

test('the live topic updates the list and the USB section keeps its setup link', async ({ page }) => {
  const agent = await mockAgent(page, [dev()]);
  await page.goto('/#/devices');
  await expect(rowOf(page, 'Pixel 7').getByTestId('device-status')).toHaveText('Offline');
  agent.devices[0]!.online = true;
  agent.publish();
  await expect(rowOf(page, 'Pixel 7').getByTestId('device-status')).toHaveText('Online');
  await expect(page.getByText('No phone on USB.')).toBeVisible();
  await page.getByRole('link', { name: 'Run the setup guide' }).click();
  await expect(page).toHaveURL(/#\/welcome$/);
});

test('on a 375 px wide screen the dialog and the list do not overflow', async ({ page }) => {
  await page.setViewportSize({ width: 375, height: 740 });
  const agent = await mockAgent(page, [dev({ name: 'A very long device name that keeps going', online: true })]);
  await page.goto('/#/devices');
  const overflow = () => page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(await overflow()).toBeLessThanOrEqual(0);
  await page.getByRole('button', { name: 'Pair a phone' }).click();
  await expect(dialog(page).getByTestId('pair-code')).toBeVisible();
  const box = await dialog(page).boundingBox();
  expect(box!.x).toBeGreaterThanOrEqual(0);
  expect(box!.x + box!.width).toBeLessThanOrEqual(375);
  expect(await overflow()).toBeLessThanOrEqual(0);
  expect(await dialog(page).evaluate((el) => el.scrollWidth - el.clientWidth)).toBeLessThanOrEqual(0);
  expect(agent.pairing).not.toBeNull();
});
