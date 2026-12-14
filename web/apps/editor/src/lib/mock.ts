import type { FetchFn } from './api';
import type { SocketLike } from './hub';
import { USB_TOPIC, type UsbDevice } from './usb';

// An in-memory stand-in for the agent, used when the user chooses "Preview with demo data" and in unit tests.
// It follows the same rules as the real endpoints: session cookie bootstrap, If-Match revisions, the onboarding
// endpoints and the `devices.usb` hub topic.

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
}

export interface MockAgent {
  fetch: FetchFn;
  /** Opens a socket that speaks the hub protocol for the `devices.usb` topic. */
  openSocket: () => SocketLike;
  /** Replaces the phone list and tells every open socket. */
  setDevices: (devices: UsbDevice[]) => void;
  /** Serials the install endpoint was called with. */
  installs: string[];
}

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
  store.set('settings', { revision: 1, data: { schema: 1, onboarded: options.onboarded ?? true } });

  let devices: UsbDevice[] = options.devices ?? [demoPhone()];
  let rev = 1;
  const sockets = new Set<MockSocket>();
  const installs: string[] = [];
  const apkAvailable = options.apkAvailable ?? true;
  const linkDelay = options.linkDelayMs ?? 700;

  function publish(): void {
    rev += 1;
    for (const s of sockets) s.snap(USB_TOPIC, rev, devices);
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

    snap(topic: string, revision: number, data: unknown): void {
      if (this.open) this.onmessage?.({ data: JSON.stringify({ t: 'snap', topic, rev: revision, data }) });
    }

    send(raw: string): void {
      const msg = JSON.parse(raw) as { t: string; topics?: Array<{ topic: string }> };
      if (msg.t === 'sub' && msg.topics?.some((x) => x.topic === USB_TOPIC)) {
        setTimeout(() => this.snap(USB_TOPIC, rev, devices), 0);
      }
    }

    close(): void {
      this.open = false;
      sockets.delete(this);
    }
  }

  const view = (entry: Entry) => ({ revision: `demo-${entry.revision}`, data: entry.data });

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
        entry.revision += 1;
        entry.data = JSON.parse(String(init?.body ?? 'null')) as unknown;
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
    installs
  };
}
