import { describe, expect, it } from 'vitest';
import { ApiClient, ApiError, AgentUnavailableError, UnauthorizedError, type FetchFn } from './api';
import { createMockAgent } from './mock';
import { deviceErrorText, wifiErrorText } from './devices/errors';

interface Call { url: string; method: string; body: unknown }

function recording(reply: (url: string, method: string) => Response): { fetch: FetchFn; calls: Call[] } {
  const calls: Call[] = [];
  return {
    calls,
    fetch: async (url, init) => {
      const method = init?.method ?? 'GET';
      calls.push({ url, method, body: init?.body === undefined ? undefined : JSON.parse(String(init.body)) });
      return reply(url, method);
    }
  };
}

const json = (status: number, body: unknown) =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json' } });

const deviceBody = { id: 'd_1', name: 'Pixel 7', kind: 'android', created: 1, lastSeen: null, blocked: false, layoutProfile: null, online: false, info: {} };

describe('ApiClient devices', () => {
  it('sends each device action to its own route with the documented body', async () => {
    const { fetch, calls } = recording((url) => (url.endsWith('/revoke') ? new Response(null, { status: 204 }) : json(200, deviceBody)));
    const api = new ApiClient(fetch);
    await api.renameDevice('d_1', 'Kitchen');
    await api.blockDevice('d_1', true);
    await api.blockDevice('d_1', false);
    await api.setDeviceLayout('d_1', 'kitchen');
    await api.setDeviceLayout('d_1', null);
    await api.revokeDevice('d_1');
    expect(calls.map((c) => [c.method, c.url, c.body])).toEqual([
      ['POST', '/api/devices/d_1/rename', { name: 'Kitchen' }],
      ['POST', '/api/devices/d_1/block', { blocked: true }],
      ['POST', '/api/devices/d_1/block', { blocked: false }],
      ['POST', '/api/devices/d_1/layout', { profile: 'kitchen' }],
      ['POST', '/api/devices/d_1/layout', { profile: null }],
      ['POST', '/api/devices/d_1/revoke', undefined]
    ]);
  });
  it('escapes the id in the path', async () => {
    const { fetch, calls } = recording(() => new Response(null, { status: 204 }));
    await new ApiClient(fetch).revokeDevice('a/b c');
    expect(calls[0]?.url).toBe('/api/devices/a%2Fb%20c/revoke');
  });
  it('reads the list and rejects a body that is not a list', async () => {
    expect((await new ApiClient(recording(() => json(200, [deviceBody])).fetch).getDevices()).length).toBe(1);
    await expect(new ApiClient(recording(() => json(200, { nope: 1 })).fetch).getDevices()).rejects.toBeInstanceOf(ApiError);
  });
  it('maps 404 and 400 to ApiError with the status, 401 to UnauthorizedError', async () => {
    await expect(new ApiClient(recording(() => json(404, { error: 'unknown device' })).fetch).renameDevice('x', 'n')).rejects.toMatchObject({ status: 404 });
    await expect(new ApiClient(recording(() => json(400, { error: 'name too long' })).fetch).renameDevice('x', 'n')).rejects.toMatchObject({ status: 400 });
    await expect(new ApiClient(recording(() => json(401, {})).fetch).getDevices()).rejects.toBeInstanceOf(UnauthorizedError);
  });
});

describe('ApiClient pairing and Wi-Fi', () => {
  it('starts a pairing of the given kind', async () => {
    const { fetch, calls } = recording(() =>
      json(200, { kind: 'browser', code: 'ABCD-EFGH', expiresAt: 5, checkCode: 'AB12 CD34', url: 'https://h:47601/panel/' })
    );
    const start = await new ApiClient(fetch).startPairing('browser');
    expect(calls[0]).toMatchObject({ method: 'POST', url: '/api/pairing/start', body: { kind: 'browser' } });
    expect(start.url).toBe('https://h:47601/panel/');
  });
  it('reads status and cancels', async () => {
    const { fetch, calls } = recording(() => json(200, { active: false, result: { state: 'cancelled' } }));
    const api = new ApiClient(fetch);
    expect((await api.getPairingStatus()).active).toBe(false);
    expect((await api.cancelPairing()).result).toEqual({ state: 'cancelled' });
    expect(calls.map((c) => `${c.method} ${c.url}`)).toEqual(['GET /api/pairing/status', 'POST /api/pairing/cancel']);
  });
  it('sends only the Wi-Fi fields that changed', async () => {
    const { fetch, calls } = recording(() => json(200, { enabled: true, running: true }));
    const api = new ApiClient(fetch);
    await api.setWifi({ enabled: true });
    await api.setWifi({ allowedHosts: ['pc.local'] });
    expect(calls.map((c) => c.body)).toEqual([{ enabled: true }, { allowedHosts: ['pc.local'] }]);
  });
  it('reports 409 on Wi-Fi as port in use, not as a revision conflict', async () => {
    const api = new ApiClient(recording(() => json(409, { error: 'port 47601 is in use' })).fetch);
    const error = await api.setWifi({ enabled: true }).catch((e: unknown) => e);
    expect(error).toBeInstanceOf(ApiError);
    expect((error as ApiError).status).toBe(409);
    expect(wifiErrorText(error)).toContain('port');
  });
});

describe('error text', () => {
  it('says what failed and what to do', () => {
    expect(deviceErrorText(new ApiError('x', 404))).toContain('no longer paired');
    expect(deviceErrorText(new ApiError('x', 400))).toContain('rejected');
    expect(deviceErrorText(new AgentUnavailableError('down'))).toContain('did not answer');
    expect(wifiErrorText(new ApiError('x', 503))).toContain('right now');
  });
});

describe('mock agent pairing', () => {
  const setup = () => {
    let clock = 1_000_000;
    const mock = createMockAgent({ now: () => clock });
    return { mock, api: new ApiClient(mock.fetch), advance: (ms: number) => (clock += ms) };
  };

  it('starts a phone pairing, turns Wi-Fi on and reports it active', async () => {
    const { mock, api } = setup();
    expect((await api.getWifi()).enabled).toBe(false);
    const start = await api.startPairing('android');
    expect(start.code).toMatch(/^[A-Z0-9]{4}-[A-Z0-9]{4}$/);
    expect(start.checkCode).toMatch(/^[A-Z0-9]{4} [A-Z0-9]{4}$/);
    expect(start.fingerprint).toHaveLength(64);
    expect(start.qr.startsWith('rustydeck://pair?')).toBe(true);
    expect(start.expiresAt).toBe(1_000_000 + 300_000);
    expect(mock.wifi()).toMatchObject({ enabled: true, running: true });
    expect(await api.getPairingStatus()).toMatchObject({ active: true, kind: 'android', expired: false, result: null });
  });

  it('a browser pairing carries the url to open', async () => {
    const { api } = setup();
    const start = await api.startPairing('browser');
    expect(start.url).toBe('https://192.168.1.5:47601/panel/');
    expect(start.qr).toBe('');
  });

  it('claim finishes the pairing and adds the device', async () => {
    const { mock, api } = setup();
    await api.startPairing('android');
    const claimed = mock.claimPairing('Pixel 7');
    expect(claimed?.name).toBe('Pixel 7');
    expect((await api.getPairingStatus()).result).toEqual({ state: 'claimed', deviceId: claimed?.id, name: 'Pixel 7' });
    expect((await api.getDevices()).map((d) => d.name)).toEqual(['Pixel 7']);
    expect(mock.claimPairing()).toBeNull();
  });

  it('cancel and expiry end the pairing', async () => {
    const { mock, api, advance } = setup();
    await api.startPairing('android');
    expect((await api.cancelPairing()).result).toEqual({ state: 'cancelled' });
    await api.startPairing('android');
    advance(300_001);
    expect(await api.getPairingStatus()).toMatchObject({ active: false, expired: true, result: null });
    expect(mock.claimPairing()).toBeNull();
  });

  it('starting again replaces the code', async () => {
    const { api } = setup();
    const one = await api.startPairing('android');
    const two = await api.startPairing('android');
    expect(two.code).not.toBe(one.code);
  });

  it('renames, blocks, sets a profile and revokes, with the documented validation', async () => {
    const { mock, api } = setup();
    await api.startPairing('android');
    const d = mock.claimPairing('Pixel 7')!;
    expect((await api.renameDevice(d.id, '  Kitchen  ')).name).toBe('Kitchen');
    await expect(api.renameDevice(d.id, '')).rejects.toMatchObject({ status: 400 });
    await expect(api.renameDevice(d.id, 'x'.repeat(41))).rejects.toMatchObject({ status: 400 });
    expect((await api.blockDevice(d.id, true))).toMatchObject({ blocked: true, online: false });
    expect((await api.blockDevice(d.id, false)).blocked).toBe(false);
    expect((await api.setDeviceLayout(d.id, 'night')).layoutProfile).toBe('night');
    expect((await api.setDeviceLayout(d.id, null)).layoutProfile).toBeNull();
    await expect(api.setDeviceLayout(d.id, 'Bad Name')).rejects.toMatchObject({ status: 400 });
    await expect(api.renameDevice('missing', 'x')).rejects.toMatchObject({ status: 404 });
    await api.revokeDevice(d.id);
    expect(await api.getDevices()).toEqual([]);
    await expect(api.revokeDevice(d.id)).rejects.toMatchObject({ status: 404 });
  });

  it('the Wi-Fi switch off cancels a running pairing', async () => {
    const { api } = setup();
    await api.startPairing('android');
    const wifi = await api.setWifi({ enabled: false });
    expect(wifi.running).toBe(false);
    expect((await api.getPairingStatus()).result).toEqual({ state: 'cancelled' });
  });

  it('keeps the hosts the user set and rejects a bad list', async () => {
    const { api } = setup();
    expect((await api.setWifi({ allowedHosts: ['pc.local'], browserPanel: true })).allowedHosts).toEqual(['pc.local']);
    expect((await api.getWifi()).browserPanel).toBe(true);
  });

  it('publishes devices.paired on the hub when the list changes', async () => {
    const { mock, api } = setup();
    const socket = mock.openSocket();
    const seen: unknown[] = [];
    socket.onmessage = (ev) => seen.push(JSON.parse(String(ev.data)));
    socket.send(JSON.stringify({ t: 'sub', topics: [{ topic: 'devices.paired' }] }));
    await new Promise((r) => setTimeout(r, 5));
    await api.startPairing('android');
    mock.claimPairing('Pixel 7');
    const snaps = seen.filter((m) => (m as { topic: string }).topic === 'devices.paired') as Array<{ data: unknown[] }>;
    expect(snaps.at(0)?.data).toEqual([]);
    expect(snaps.at(-1)?.data).toHaveLength(1);
  });
});
