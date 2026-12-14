import { expect, test, type Page, type WebSocketRoute } from '@playwright/test';

// The first-run flow against a mock agent: HTTP through page.route, the hub WebSocket through routeWebSocket.
// The built editor is real; only the agent is replaced.

interface Phone {
  serial: string;
  model: string | null;
  state: string;
  linked: boolean;
  problem: string | null;
}

interface Agent {
  settings: { revision: number; data: Record<string, unknown> };
  layout: { revision: number; data: Record<string, unknown> };
  puts: Array<{ section: string; body: Record<string, unknown> }>;
  installs: string[];
  installReply: { status: number; body: Record<string, unknown> };
  apkAvailable: boolean;
  setPhones: (phones: Phone[]) => void;
  dropSocket: () => void;
}

const json = (status: number, body: unknown) => ({ status, contentType: 'application/json', body: JSON.stringify(body) });

async function mockAgent(page: Page, opts: { onboarded?: boolean } = {}): Promise<Agent> {
  let sockets: WebSocketRoute[] = [];
  let phones: Phone[] = [];
  let rev = 1;
  const agent: Agent = {
    settings: { revision: 1, data: { schema: 1, onboarded: opts.onboarded ?? false } },
    layout: {
      revision: 1,
      data: {
        schema: 1,
        home: 'home',
        grid: { cols: 12, rows: 6 },
        pages: [{ id: 'home', title: 'Home', widgets: [{ id: 'clock', type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 } }] }]
      }
    },
    puts: [],
    installs: [],
    installReply: { status: 200, body: { installed: true, serial: 'PH1' } },
    apkAvailable: true,
    setPhones: (next) => {
      phones = next;
      rev += 1;
      for (const s of sockets) s.send(JSON.stringify({ t: 'snap', topic: 'devices.usb', rev, data: phones }));
    },
    dropSocket: () => {
      for (const s of sockets) void s.close();
      sockets = [];
    }
  };

  await page.routeWebSocket('**/ws', (ws) => {
    sockets.push(ws);
    ws.onMessage((raw) => {
      const msg = JSON.parse(String(raw)) as { t: string; topics?: Array<{ topic: string }> };
      if (msg.t === 'sub' && msg.topics?.some((x) => x.topic === 'devices.usb')) {
        ws.send(JSON.stringify({ t: 'snap', topic: 'devices.usb', rev, data: phones }));
      }
    });
  });

  await page.route('**/api/**', async (route) => {
    const req = route.request();
    const url = new URL(req.url());
    const method = req.method();
    const path = url.pathname.replace(/^.*\/api/, '/api');
    if (path === '/api/session') {
      return route.fulfill(method === 'POST' ? json(204, {}) : json(200, { authenticated: true, agentVersion: 'test', demo: false }));
    }
    if (path === '/api/onboarding/status') return route.fulfill(json(200, { apkAvailable: agent.apkAvailable }));
    if (path === '/api/onboarding/install-app') {
      const body = req.postDataJSON() as { serial: string };
      agent.installs.push(body.serial);
      if (agent.installReply.status === 200) {
        phones = phones.map((p) => (p.serial === body.serial ? { ...p, problem: null, linked: true } : p));
        // The device loop links the phone a moment after the install.
        setTimeout(() => agent.setPhones(phones), 150);
      }
      return route.fulfill(json(agent.installReply.status, agent.installReply.body));
    }
    const section = path.startsWith('/api/config/') ? path.slice('/api/config/'.length) : '';
    const entry = section === 'settings' ? agent.settings : section === 'layouts/default' ? agent.layout : null;
    if (!entry) return route.fulfill(json(404, { error: 'unknown section' }));
    if (method === 'GET') return route.fulfill(json(200, { revision: `r${entry.revision}`, data: entry.data }));
    if (method === 'PUT') {
      const sent = (req.headers()['if-match'] ?? '').replace(/"/g, '');
      if (sent !== `r${entry.revision}`) return route.fulfill(json(409, { revision: `r${entry.revision}`, data: entry.data }));
      entry.revision += 1;
      entry.data = req.postDataJSON() as Record<string, unknown>;
      agent.puts.push({ section, body: entry.data });
      return route.fulfill(json(200, { revision: `r${entry.revision}`, data: entry.data }));
    }
    return route.fulfill(json(405, {}));
  });
  return agent;
}

const phone = (over: Partial<Phone> = {}): Phone => ({
  serial: 'PH1',
  model: 'Pixel_7',
  state: 'device',
  linked: false,
  problem: null,
  ...over
});

function watchConsole(page: Page): string[] {
  const errors: string[] = [];
  page.on('console', (m) => {
    if (m.type() === 'error') errors.push(m.text());
  });
  page.on('pageerror', (e) => errors.push(e.message));
  return errors;
}

const row = (page: Page, name: string) => page.getByRole('list', { name: 'USB connection checklist' }).getByRole('listitem').filter({ hasText: name });

test('a fresh install opens the guide and walks from no phone to a finished layout', async ({ page }) => {
  const errors = watchConsole(page);
  const agent = await mockAgent(page);
  await page.goto('/');
  await expect(page).toHaveURL(/#\/welcome$/);
  await expect(page.getByRole('heading', { level: 1, name: 'Set up RustyDeck' })).toBeVisible();

  // Empty: no phone yet.
  await expect(row(page, 'Phone detected')).toContainText('Needs you');
  await expect(row(page, 'Phone detected')).toContainText('No phone found.');
  await expect(page.getByText('Plug the phone in with a USB data cable')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Continue' })).toHaveCount(0);

  // The phone appears but has not allowed this computer.
  agent.setPhones([phone({ state: 'unauthorized' })]);
  await expect(page.getByText('Phone: Pixel 7')).toBeVisible();
  await expect(row(page, 'USB debugging allowed')).toContainText('has not allowed this computer');
  await expect(page.getByText('tap Allow on the USB debugging prompt')).toBeVisible();

  // Allowed, but the app is missing: the real problem code becomes a sentence and an install button.
  agent.setPhones([phone({ problem: 'app_missing' })]);
  await expect(row(page, 'RustyDeck app installed')).toContainText('The RustyDeck app is not on this phone.');
  const install = page.getByRole('button', { name: 'Install the app' });
  await expect(install).toBeEnabled();
  await install.click();
  await expect.poll(() => agent.installs).toEqual(['PH1']);
  await expect(page.getByText('The app is installed.')).toBeVisible();

  // The agent links the phone and the list turns done by itself.
  await expect(row(page, 'Phone linked to this computer')).toContainText('Done');
  await page.getByRole('button', { name: 'Continue' }).click();

  // Pick a look.
  await expect(page.getByRole('heading', { name: 'Pick a look for the first page' })).toBeFocused();
  await page.getByRole('radio', { name: /Desk clock/ }).check();
  await page.getByRole('button', { name: 'Use Desk clock' }).click();

  await expect(page.getByRole('heading', { name: 'Setup is finished' })).toBeVisible();
  expect(agent.puts.map((p) => p.section)).toEqual(['layouts/default', 'settings']);
  const layout = agent.puts[0]?.body as { home: string; pages: Array<{ id: string; widgets: unknown[] }> };
  expect(layout.pages.map((p) => p.id)).toEqual(['home', 'clock']);
  expect(layout.home).toBe('clock');
  expect(layout.pages[1]?.widgets).toHaveLength(3);
  expect(agent.puts[1]?.body.onboarded).toBe(true);

  await page.getByRole('link', { name: 'Open the layout editor' }).click();
  await expect(page).toHaveURL(/#\/layout$/);
  expect(errors).toEqual([]);
});

test('an install the agent refuses shows its reason and a next action', async ({ page }) => {
  const agent = await mockAgent(page);
  agent.installReply = { status: 502, body: { error: 'install_failed', reason: 'INSTALL_FAILED_USER_RESTRICTED' } };
  await page.goto('/#/welcome');
  agent.setPhones([phone({ problem: 'app_missing' })]);
  await page.getByRole('button', { name: 'Install the app' }).click();
  await expect(page.getByRole('alert').filter({ hasText: 'Install via USB' })).toBeVisible();
  // The button comes back so the user can try again after changing the phone setting.
  await expect(page.getByRole('button', { name: 'Install the app' })).toBeEnabled();
});

test('a missing app package disables the install and explains where to put it', async ({ page }) => {
  const agent = await mockAgent(page);
  agent.apkAvailable = false;
  await page.goto('/#/welcome');
  agent.setPhones([phone({ problem: 'app_missing' })]);
  await expect(page.getByText('rustydeck.apk beside the agent')).toBeVisible();
  await expect(page.getByRole('button', { name: 'Install the app' })).toBeDisabled();
  agent.apkAvailable = true;
  await page.getByRole('button', { name: 'Check again' }).click();
  await expect(page.getByRole('button', { name: 'Install the app' })).toBeEnabled();
});

test('losing the live feed says so and recovers', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/welcome');
  agent.setPhones([phone({ linked: true })]);
  await expect(row(page, 'Phone linked to this computer')).toContainText('Done');
  agent.dropSocket();
  await expect(page.getByText('The live feed from the agent is not reachable')).toBeVisible();
  await expect(page.getByText('The live feed from the agent is not reachable')).toBeHidden({ timeout: 8000 });
});

test('skip, back and a failing save are all reachable and work by keyboard', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/welcome');
  await page.getByRole('button', { name: 'Skip, connect later' }).click();
  await page.getByRole('radio', { name: /Start empty/ }).focus();
  await page.keyboard.press('Space');
  await expect(page.getByRole('button', { name: 'Finish without changes' })).toBeVisible();
  await page.getByRole('button', { name: 'Back' }).click();
  await expect(page.getByRole('heading', { name: 'Connect your phone with a USB cable' })).toBeVisible();

  await page.getByRole('button', { name: 'Skip, connect later' }).click();
  await page.getByRole('radio', { name: /System overview/ }).check();
  agent.layout.revision = 1;
  await page.route('**/api/config/layouts/default', (route) =>
    route.request().method() === 'PUT' ? route.fulfill(json(500, { error: 'config error' })) : route.fallback()
  );
  await page.getByRole('button', { name: 'Use System overview' }).click();
  await expect(page.getByRole('alert')).toContainText('Could not finish setup.');
  expect(agent.settings.data.onboarded).toBe(false);
  await expect(page.getByRole('button', { name: 'Try again' })).toBeEnabled();
});

test('skip setup writes the flag and leaves the layout alone', async ({ page }) => {
  const agent = await mockAgent(page);
  await page.goto('/#/welcome');
  await page.getByRole('button', { name: 'Skip setup' }).click();
  await expect(page).toHaveURL(/#\/layout$/);
  expect(agent.puts.map((p) => p.section)).toEqual(['settings']);
  expect(agent.settings.data.onboarded).toBe(true);
  // Opening the editor again no longer shows the guide.
  await page.goto('/');
  await expect(page.getByRole('heading', { level: 1, name: 'Layout' })).toBeVisible();
});

test('an explicit link and a finished install are never redirected', async ({ page }) => {
  await mockAgent(page);
  await page.goto('/#/settings');
  await expect(page.getByRole('heading', { level: 1, name: 'Settings' })).toBeVisible();
  await expect(page).toHaveURL(/#\/settings$/);

  const page2 = await page.context().newPage();
  await mockAgent(page2, { onboarded: true });
  await page2.goto('/');
  await expect(page2.getByRole('heading', { level: 1, name: 'Layout' })).toBeVisible();
});

test('the Devices page links to the guide, and the guide fits a phone screen', async ({ page }) => {
  await mockAgent(page, { onboarded: true });
  await page.setViewportSize({ width: 360, height: 740 });
  await page.goto('/#/devices');
  await page.getByRole('link', { name: 'Run the setup guide' }).click();
  await expect(page).toHaveURL(/#\/welcome$/);
  const overflow = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow).toBeLessThanOrEqual(0);
  await page.getByRole('button', { name: 'Skip, connect later' }).click();
  const overflow2 = await page.evaluate(() => document.documentElement.scrollWidth - document.documentElement.clientWidth);
  expect(overflow2).toBeLessThanOrEqual(0);
});
