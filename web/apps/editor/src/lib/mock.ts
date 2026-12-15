import type { FetchFn } from './api';
import type { SocketLike } from './hub';
import { PAIRED_TOPIC, type PairedDevice, type PairingResult, type PairKind, type PairingStart, type WifiStatus } from './pairing';
import { phoneProblem } from './mock-phone';
import { weatherProblem, weatherSearch } from './mock-weather';
import { createAutomationMock, DEMO_CAPS, type AutomationMock } from './mock-automation';
import { USB_TOPIC, type UsbDevice } from './usb';

// An in-memory stand-in for the agent, used when the user chooses "Preview with demo data" and in unit tests.
// It follows the same rules as the real endpoints: session cookie bootstrap, If-Match revisions, the onboarding
// endpoints, the pairing and device endpoints (docs/pairing-api.md) and the `devices.usb` and `devices.paired` hub topics.

interface Entry {
  revision: number;
  data: unknown;
}

export interface MockOptions {
  /** Value of the `onboarded` setting. The demo starts finished so the layout editor opens first. */
  onboarded?: boolean;
  /** The phone list the hub topic starts with. */
  devices?: UsbDevice[];
  /** Whether the app package exists for the install endpoint. */
  apkAvailable?: boolean;
  /** Milliseconds between an install and the phone showing as linked. */
  linkDelayMs?: number;
  /** Paired devices the list starts with. The demo starts with none. */
  paired?: PairedDevice[];
  /** The clock, in Unix milliseconds. Tests pass a fake one. */
  now?: () => number;
}

export interface MockAgent {
  fetch: FetchFn;
  /** Opens a socket that speaks the hub protocol for the `devices.usb` topic. */
  openSocket: () => SocketLike;
  /** Replaces the phone list and tells every open socket. */
  setDevices: (devices: UsbDevice[]) => void;
  /** Serials the install endpoint was called with. */
  installs: string[];
  /** Plays the part of a phone or browser that enters the running pairing code. Null when none is running. */
  claimPairing: (name?: string) => PairedDevice | null;
  /** Makes the running pairing code run out now. */
  expirePairing: () => void;
  /** Sets the online flag of a paired device and tells the topic. */
  setOnline: (id: string, online: boolean) => void;
  /** The paired devices as the agent holds them. */
  paired: () => PairedDevice[];
  /** The Wi-Fi state as the agent holds it. */
  wifi: () => WifiStatus;
  /** Shortcut test log and push values for the automation screens. */
  automation: AutomationMock;
}

const DEMO_FINGERPRINT = '3f9a1c7e5b2d4a60918c7e5d3b1f0a2c4e6d8b0a1c3e5f7092b4d6f8a0c2e4a6';
const PAIRING_CODES = ['ABCD-EFGH', 'JKMN-PQRS', 'TUVW-XYZ2'];

function json(status: number, body: unknown): Response {
  return new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });
}

/** A fresh demo phone that has USB debugging on and no app yet. */
export function demoPhone(): UsbDevice {
  return { serial: 'DEMO0001', model: 'Demo phone', state: 'device', linked: false, problem: 'app_missing' };
}

export function createMockAgent(options: MockOptions = {}): MockAgent {
  const store = new Map<string, Entry>();
  // Demo layout: one page with two widgets, so the canvas has something to show. It sits under the demo banner.
  store.set('layouts/default', {
    revision: 1,
    data: {
      schema: 1,
      home: 'home',
      grid: { cols: 12, rows: 6 },
      pages: [
        {
          id: 'home',
          title: 'Home',
          widgets: [
            { id: 'clock', type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 } },
            { id: 'metric', type: 'metric', at: { x: 4, y: 0, w: 4, h: 3 }, options: { metric: 'sys.cpu.usage', style: 'gauge' } }
          ]
        }
      ]
    }
  });
  store.set('actions', { revision: 1, data: { actions: [] } });
  store.set('rules', { revision: 1, data: { rules: [] } });
  store.set('appearance', { revision: 1, data: { schema: 1, profile: {}, pages: {}, widgets: {} } });
  store.set('themes', { revision: 1, data: { schema: 1, themes: [] } });
  store.set('phone', { revision: 1, data: { schema: 1 } });
  store.set('weather', { revision: 1, data: { schema: 1, enabled: false } });
  store.set('settings', { revision: 1, data: { schema: 1, onboarded: options.onboarded ?? true } });

  let devices: UsbDevice[] = options.devices ?? [demoPhone()];
  let rev = 1;
  const sockets = new Set<MockSocket>();
  const installs: string[] = [];
  const apkAvailable = options.apkAvailable ?? true;
  const linkDelay = options.linkDelayMs ?? 700;

  const clock = options.now ?? (() => Date.now());
  let paired: PairedDevice[] = options.paired ?? [];
  let pairedRev = 1;
  let rulesRev = 1;
  let wifi: WifiStatus = {
    enabled: false,
    running: false,
    port: 47601,
    fingerprint: DEMO_FINGERPRINT,
    checkCode: 'AB12 CD34',
    browserPanel: false,
    hosts: ['192.168.1.5'],
    allowedHosts: [],
    error: null
  };
  let pairing: { kind: PairKind; code: string; expiresAt: number; total: number; result: PairingResult | null } | null = null;
  let pairingCount = 0;
  let deviceCount = 0;

  function publish(): void {
    rev += 1;
    for (const s of sockets) s.snap(USB_TOPIC, rev, devices);
  }

  function publishPaired(): void {
    pairedRev += 1;
    for (const s of sockets) s.snap(PAIRED_TOPIC, pairedRev, paired);
  }

  function pairingActive(): boolean {
    return pairing !== null && pairing.result === null && clock() < pairing.expiresAt;
  }

  function pairingStatus(): Record<string, unknown> {
    if (!pairing) {
      return { active: false, kind: null, code: null, expiresInSecs: 0, attemptsLeft: 0, expired: false, result: null };
    }
    const left = Math.max(0, pairing.expiresAt - clock());
    return {
      active: pairingActive(),
      kind: pairing.kind,
      code: pairing.code,
      expiresInSecs: Math.ceil(left / 1000),
      attemptsLeft: 10,
      expired: pairing.result === null && left === 0,
      result: pairing.result
    };
  }

  function startPairing(kind: PairKind): PairingStart {
    pairingCount += 1;
    const code = PAIRING_CODES[(pairingCount - 1) % PAIRING_CODES.length] ?? 'ABCD-EFGH';
    const total = 300_000;
    pairing = { kind, code, expiresAt: clock() + total, total, result: null };
    wifi = { ...wifi, enabled: true, running: true, error: null };
    const link = `rustydeck://pair?v=1&name=DEMO-PC&fp=${DEMO_FINGERPRINT}&port=47601&hosts=192.168.1.5&code=${code.replace('-', '')}`;
    return {
      kind,
      code,
      expiresAt: pairing.expiresAt,
      expiresInSecs: total / 1000,
      attempts: 10,
      checkCode: 'AB12 CD34',
      fingerprint: DEMO_FINGERPRINT,
      port: 47601,
      hosts: ['192.168.1.5'],
      name: 'DEMO-PC',
      qr: kind === 'android' ? link : '',
      link: kind === 'android' ? link : '',
      url: kind === 'browser' ? 'https://192.168.1.5:47601/panel/' : null
    };
  }

  function claimPairing(name?: string): PairedDevice | null {
    if (!pairing || !pairingActive()) return null;
    deviceCount += 1;
    const device: PairedDevice = {
      id: `d_${String(deviceCount).padStart(12, '0')}`,
      name: name ?? (pairing.kind === 'android' ? 'Demo phone' : 'Demo browser'),
      kind: pairing.kind,
      created: clock(),
      lastSeen: clock(),
      blocked: false,
      layoutProfile: null,
      online: true,
      info: pairing.kind === 'android' ? { model: 'Demo phone', os: '15', app: '0.1.0', locale: 'en-US' } : {}
    };
    paired = [...paired, device];
    pairing = { ...pairing, result: { state: 'claimed', deviceId: device.id, name: device.name } };
    publishPaired();
    return device;
  }

  class MockSocket implements SocketLike {
    onopen: (() => void) | null = null;
    onmessage: ((ev: { data: unknown }) => void) | null = null;
    onclose: (() => void) | null = null;
    onerror: (() => void) | null = null;
    private open = true;

    constructor() {
      sockets.add(this);
      setTimeout(() => this.onopen?.(), 0);
    }

    private readonly subscribed = new Set<string>();

    snap(topic: string, revision: number, data: unknown): void {
      if (this.open && this.subscribed.has(topic)) {
        this.onmessage?.({ data: JSON.stringify({ t: 'snap', topic, rev: revision, data }) });
      }
    }

    send(raw: string): void {
      const msg = JSON.parse(raw) as { t: string; req?: number; action?: string; args?: unknown; topics?: Array<{ topic: string } | string> };
      if (msg.t === 'act' && typeof msg.req === 'number') {
        const outcome = automation.act(String(msg.action ?? ''), msg.args);
        const reply = outcome.ok
          ? { t: 'res', req: msg.req, ok: true }
          : { t: 'res', req: msg.req, ok: false, error: { code: outcome.code, message: outcome.message } };
        setTimeout(() => this.open && this.onmessage?.({ data: JSON.stringify(reply) }), 0);
        return;
      }
      if (msg.t === 'unsub') {
        for (const topic of msg.topics ?? []) this.subscribed.delete(typeof topic === 'string' ? topic : topic.topic);
        return;
      }
      if (msg.t !== 'sub') return;
      for (const item of msg.topics ?? []) {
        const topic = typeof item === 'string' ? item : item.topic;
        this.subscribed.add(topic);
        if (topic === USB_TOPIC) setTimeout(() => this.snap(USB_TOPIC, rev, devices), 0);
        if (topic === PAIRED_TOPIC) setTimeout(() => this.snap(PAIRED_TOPIC, pairedRev, paired), 0);
        if (topic === 'caps') setTimeout(() => this.snap('caps', 1, DEMO_CAPS), 0);
        if (topic === 'rules.state') setTimeout(() => this.snap('rules.state', rulesRev, automation.rulesState()), 0);
      }
    }

    close(): void {
      this.open = false;
      sockets.delete(this);
    }
  }

  const view = (entry: Entry) => ({ revision: `demo-${entry.revision}`, data: entry.data });

  function bodyOf(init?: RequestInit): Record<string, unknown> {
    try {
      const parsed: unknown = JSON.parse(String(init?.body ?? '{}'));
      return typeof parsed === 'object' && parsed !== null && !Array.isArray(parsed) ? (parsed as Record<string, unknown>) : {};
    } catch {
      return {};
    }
  }

  function updateDevice(id: string, change: (d: PairedDevice) => PairedDevice): PairedDevice | null {
    const current = paired.find((d) => d.id === id);
    if (!current) return null;
    const next = change(current);
    paired = paired.map((d) => (d.id === id ? next : d));
    publishPaired();
    return next;
  }

  // The same routes, status codes and validation as docs/pairing-api.md.
  function pairingRoutes(path: string, method: string, init?: RequestInit): Response {
    if (path === '/api/devices' && method === 'GET') return json(200, paired);
    const deviceRoute = /^\/api\/devices\/([^/]+)\/(rename|block|revoke|layout)$/.exec(path);
    if (deviceRoute && method === 'POST') {
      const id = decodeURIComponent(deviceRoute[1] ?? '');
      const action = deviceRoute[2];
      const body = bodyOf(init);
      if (!paired.some((d) => d.id === id)) return json(404, { error: 'unknown device' });
      if (action === 'revoke') {
        paired = paired.filter((d) => d.id !== id);
        publishPaired();
        return new Response(null, { status: 204 });
      }
      if (action === 'rename') {
        const name = typeof body.name === 'string' ? body.name.trim() : '';
        if ([...name].length < 1 || [...name].length > 40) return json(400, { error: 'name must be 1 to 40 characters' });
        return json(200, updateDevice(id, (d) => ({ ...d, name })));
      }
      if (action === 'block') {
        const blocked = body.blocked === undefined ? true : body.blocked === true;
        return json(200, updateDevice(id, (d) => ({ ...d, blocked, online: blocked ? false : d.online })));
      }
      const profile = body.profile;
      if (profile !== null && (typeof profile !== 'string' || !/^[a-z0-9_-]{1,64}$/.test(profile))) {
        return json(400, { error: 'invalid profile' });
      }
      return json(200, updateDevice(id, (d) => ({ ...d, layoutProfile: profile })));
    }
    if (path === '/api/pairing/start' && method === 'POST') {
      const kind = bodyOf(init).kind ?? 'android';
      if (kind !== 'android' && kind !== 'browser') return json(400, { error: 'unknown kind' });
      return json(200, startPairing(kind));
    }
    if (path === '/api/pairing/status' && method === 'GET') return json(200, pairingStatus());
    if (path === '/api/pairing/cancel' && method === 'POST') {
      if (pairing && pairingActive()) pairing = { ...pairing, result: { state: 'cancelled' } };
      return json(200, pairingStatus());
    }
    if (path === '/api/wifi' && method === 'GET') return json(200, wifi);
    if (path === '/api/wifi' && method === 'POST') {
      const body = bodyOf(init);
      if (body.allowedHosts !== undefined && !(Array.isArray(body.allowedHosts) && body.allowedHosts.every((h) => typeof h === 'string'))) {
        return json(400, { error: 'allowedHosts must be a list of strings' });
      }
      const enabled = typeof body.enabled === 'boolean' ? body.enabled : wifi.enabled;
      wifi = {
        ...wifi,
        enabled,
        running: enabled,
        browserPanel: typeof body.browserPanel === 'boolean' ? body.browserPanel : wifi.browserPanel,
        allowedHosts: Array.isArray(body.allowedHosts) ? (body.allowedHosts as string[]) : wifi.allowedHosts
      };
      if (!enabled && pairing && pairingActive()) pairing = { ...pairing, result: { state: 'cancelled' } };
      return json(200, wifi);
    }
    return json(404, { error: 'not found' });
  }

  const automation = createAutomationMock(
    clock,
    () => {
      rulesRev += 1;
      for (const s of sockets) s.snap('rules.state', rulesRev, automation.rulesState());
    },
    () => {
      const list = (store.get('actions')?.data as { actions?: unknown } | undefined)?.actions;
      if (!Array.isArray(list)) return [];
      return list.flatMap((a: unknown) => (typeof a === 'object' && a !== null && typeof (a as { id?: unknown }).id === 'string' ? [(a as { id: string }).id] : []));
    }
  );
  const handler: FetchFn = async (input, init) => {
    const method = (init?.method ?? 'GET').toUpperCase();
    const url = new URL(input, 'http://demo.invalid');

    if (url.pathname === '/api/session') {
      if (method === 'POST') return json(200, {});
      return json(200, { authenticated: true, agentVersion: 'demo', demo: true });
    }

    if (url.pathname === '/api/onboarding/status' && method === 'GET') return json(200, { apkAvailable });
    if (url.pathname === '/api/onboarding/install-app' && method === 'POST') {
      const body = JSON.parse(String(init?.body ?? '{}')) as { serial?: string };
      const device = devices.find((d) => d.serial === body.serial);
      if (!device) return json(404, { error: 'unknown_device', message: 'No phone with that serial is connected.' });
      if (device.state !== 'device') return json(409, { error: 'device_not_ready', state: device.state });
      if (!apkAvailable) return json(503, { error: 'apk_missing' });
      installs.push(device.serial);
      setTimeout(() => {
        devices = devices.map((d) => (d.serial === device.serial ? { ...d, linked: true, problem: null } : d));
        publish();
      }, linkDelay);
      return json(200, { installed: true, serial: device.serial });
    }

    if (url.pathname.startsWith('/api/devices') || url.pathname.startsWith('/api/pairing') || url.pathname === '/api/wifi') {
      return pairingRoutes(url.pathname, method, init);
    }

    if (url.pathname === '/api/weather/search' && method === 'GET') {
      const found = weatherSearch(url.searchParams.get('q') ?? '');
      return json(found.status, found.body);
    }

    const extra = automation.handle(url.pathname, method, init);
    if (extra) return extra;

    const prefix = '/api/config/';
    if (url.pathname.startsWith(prefix)) {
      const section = url.pathname.slice(prefix.length);
      const entry = store.get(section);
      if (!entry) return json(404, { error: 'unknown section' });
      if (method === 'GET') return json(200, view(entry));
      if (method === 'PUT') {
        const headers = new Headers(init?.headers);
        const sent = headers.get('If-Match')?.replace(/"/g, '');
        if (sent !== `demo-${entry.revision}`) return json(409, view(entry));
        const body = JSON.parse(String(init?.body ?? 'null')) as unknown;
        if (section === 'phone') {
          const problem = phoneProblem(body);
          if (problem) return json(400, { error: 'invalid', message: problem });
        }
        if (section === 'weather') {
          const problem = weatherProblem(body);
          if (problem) return json(400, { error: 'invalid', message: problem });
        }
        entry.revision += 1;
        entry.data = body;
        return json(200, view(entry));
      }
    }
    return json(404, { error: 'not found' });
  };

  return {
    fetch: handler,
    openSocket: () => new MockSocket(),
    setDevices: (next) => {
      devices = next;
      publish();
    },
    installs,
    claimPairing,
    expirePairing: () => {
      if (pairing) pairing = { ...pairing, expiresAt: clock() };
    },
    setOnline: (id, online) => {
      updateDevice(id, (d) => ({ ...d, online, lastSeen: online ? clock() : d.lastSeen }));
    },
    paired: () => paired,
    wifi: () => wifi,
    automation
  };
}
