import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { get } from '@rustydeck/sdk';
import { caretAfter, countBefore, formatCode, isCompleteCode, normalizeCode } from './code';
import { agentReachable, browserDeviceName, claimPairing } from './claim';
import { activePc, createAccess } from './access';
import PairingScreen from './PairingScreen.svelte';
import { createWakeLock, wakeLockSupported } from '../wakelock';
import { describeActionError } from '../widgets/context';
import { createPanelI18n } from '../i18n';
import { mountInto, settled } from '../widgets/harness';
import { Session } from '../store/session';
import { fakeTransport, type FakeSocket } from '../store/fake';

const t = createPanelI18n().t;

function res(status: number, body: unknown, headers: Record<string, string> = {}): Response {
  return new Response(typeof body === 'string' ? body : JSON.stringify(body), { status, headers });
}

describe('code formatting', () => {
  it('formats while typing, without a dangling dash', () => {
    expect(formatCode('')).toBe('');
    expect(formatCode('abcd')).toBe('ABCD');
    expect(formatCode('abcde')).toBe('ABCD-E');
    expect(formatCode('ABCDEFGH')).toBe('ABCD-EFGH');
  });
  it('accepts pasted codes with dash, spaces, lowercase and surrounding text', () => {
    expect(formatCode(' abcd-efgh ')).toBe('ABCD-EFGH');
    expect(formatCode('abcd efgh')).toBe('ABCD-EFGH');
    expect(normalizeCode('ab_cd.ef gh23')).toBe('ABCDEFGH');
  });
  it('knows when the code is complete', () => {
    expect(isCompleteCode('abcd-efg')).toBe(false);
    expect(isCompleteCode('abcd-efgh')).toBe(true);
  });
  it('keeps the caret on the same character when the dash is inserted', () => {
    expect(caretAfter('ABCD-E', 5)).toBe(6);
    expect(caretAfter('ABCD-EFGH', 4)).toBe(4);
    expect(caretAfter('ABCD-EFGH', 0)).toBe(0);
    expect(countBefore('abcd-ef', 6)).toBe(5);
  });
});

describe('device name', () => {
  it('is short and names the browser and system', () => {
    expect(browserDeviceName('Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 Chrome/126.0 Safari/537.36')).toBe('Chrome on Windows');
    expect(browserDeviceName('Mozilla/5.0 (Windows NT 10.0) Chrome/126.0 Safari/537.36 Edg/126.0')).toBe('Edge on Windows');
    expect(browserDeviceName('Mozilla/5.0 (Linux; Android 14) Chrome/126.0 Mobile Safari/537.36')).toBe('Chrome on Android');
    expect(browserDeviceName('')).toBe('Browser');
    expect(browserDeviceName('x'.repeat(100) + ' Firefox/1 Linux').length).toBeLessThanOrEqual(40);
  });
});

describe('claim', () => {
  it('posts the normalized code same-origin with kind browser', async () => {
    const f = vi.fn().mockResolvedValue(res(200, { deviceId: 'd_1', kind: 'browser', name: 'MY-PC', checkCode: 'AB12 CD34' }));
    const r = await claimPairing('abcd-efgh', { deviceName: 'Chrome on Windows', fetchFn: f });
    expect(r).toEqual({ ok: true, name: 'MY-PC', checkCode: 'AB12 CD34' });
    const [url, init] = f.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('/pair/claim');
    expect(init.method).toBe('POST');
    expect(init.credentials).toBe('same-origin');
    expect(JSON.parse(String(init.body))).toEqual({ code: 'ABCDEFGH', deviceName: 'Chrome on Windows', kind: 'browser' });
  });
  it.each([
    [403, 'invalid_code'],
    [410, 'expired'],
    [503, 'unavailable'],
    [400, 'bad_request']
  ])('maps %i %s', async (status, code) => {
    const r = await claimPairing('ABCDEFGH', { fetchFn: async () => res(status, { error: { code, message: 'x' } }) });
    expect(r).toEqual({ ok: false, error: code });
  });
  it.each(['locked', 'rate_limited'])('keeps Retry-After for %s', async (code) => {
    const r = await claimPairing('ABCDEFGH', { fetchFn: async () => res(429, { error: { code, message: 'x' } }, { 'Retry-After': '42' }) });
    expect(r).toEqual({ ok: false, error: code, retryAfterSec: 42 });
  });
  it('treats a bare 429 as rate limited and an unknown reply as unknown', async () => {
    expect(await claimPairing('ABCDEFGH', { fetchFn: async () => res(429, 'slow down', { 'Retry-After': '7' }) })).toEqual({ ok: false, error: 'rate_limited', retryAfterSec: 7 });
    expect(await claimPairing('ABCDEFGH', { fetchFn: async () => res(500, 'boom') })).toEqual({ ok: false, error: 'unknown' });
  });
  it('says not_here when the address has no pairing endpoint, and network when it cannot connect', async () => {
    expect(await claimPairing('ABCDEFGH', { fetchFn: async () => res(404, '') })).toEqual({ ok: false, error: 'not_here' });
    expect(await claimPairing('ABCDEFGH', { fetchFn: async () => Promise.reject(new TypeError('Failed to fetch')) })).toEqual({ ok: false, error: 'network' });
  });
  it('does not undo a pairing when the success body is unreadable', async () => {
    expect(await claimPairing('ABCDEFGH', { fetchFn: async () => res(200, 'not json') })).toEqual({ ok: true, name: '', checkCode: null });
  });
  it('probes /healthz', async () => {
    expect(await agentReachable({ fetchFn: async () => res(200, 'ok') })).toBe(true);
    expect(await agentReachable({ fetchFn: async () => res(503, '') })).toBe(false);
    expect(await agentReachable({ fetchFn: async () => Promise.reject(new Error('down')) })).toBe(false);
  });
});

describe('pairing screen', () => {
  afterEach(() => {
    document.body.innerHTML = '';
    vi.useRealTimers();
  });
  function mountScreen(claim: ReturnType<typeof vi.fn>, reason: 'unpaired' | 'revoked' = 'unpaired') {
    const onpaired = vi.fn();
    const m = mountInto(PairingScreen, { t, claim, onpaired, reason });
    const input = m.target.querySelector('input') as HTMLInputElement;
    const submit = m.target.querySelector('button[type="submit"]') as HTMLButtonElement;
    const type = (v: string) => {
      input.value = v;
      input.dispatchEvent(new Event('input', { bubbles: true }));
      flushSync();
    };
    return { ...m, input, submit, type, onpaired };
  }

  it('formats the input, enables the button at 8 characters and submits on Enter', async () => {
    const claim = vi.fn().mockResolvedValue({ ok: true, name: 'MY-PC', checkCode: 'AB12 CD34' });
    const s = mountScreen(claim);
    expect(s.submit.disabled).toBe(true);
    s.type('abcdefg');
    expect(s.input.value).toBe('ABCD-EFG');
    expect(s.submit.disabled).toBe(true);
    s.type('abcd-efgh');
    expect(s.submit.disabled).toBe(false);
    s.target.querySelector('form')?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await settled();
    expect(claim).toHaveBeenCalledWith('ABCD-EFGH');
    expect(s.target.textContent).toContain('Paired with MY-PC');
    expect(s.target.textContent).toContain('AB12 CD34');
    (s.target.querySelector('button.primary') as HTMLButtonElement).click();
    expect(s.onpaired).toHaveBeenCalledTimes(1);
    s.destroy();
  });

  it('shows the agent error in words, marks the field invalid and clears it on typing', async () => {
    const s = mountScreen(vi.fn().mockResolvedValue({ ok: false, error: 'invalid_code' }));
    s.type('ABCDEFGH');
    s.target.querySelector('form')?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await settled();
    expect(s.target.querySelector('[role="alert"]')?.textContent).toContain('That code did not work');
    expect(s.input.getAttribute('aria-invalid')).toBe('true');
    s.type('ABCDEFGJ');
    expect(s.target.querySelector('[role="alert"]')).toBeNull();
    s.destroy();
  });

  it('shows Retry-After as a countdown and keeps the button off until it ends', async () => {
    const s = mountScreen(vi.fn().mockResolvedValue({ ok: false, error: 'locked', retryAfterSec: 2 }));
    s.type('ABCDEFGH');
    vi.useFakeTimers();
    s.target.querySelector('form')?.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
    await vi.advanceTimersByTimeAsync(0);
    flushSync();
    expect(s.target.querySelector('[role="alert"]')?.textContent).toContain('Try again in 2 s');
    expect(s.submit.disabled).toBe(true);
    await vi.advanceTimersByTimeAsync(1000);
    flushSync();
    expect(s.target.querySelector('[role="alert"]')?.textContent).toContain('Try again in 1 s');
    await vi.advanceTimersByTimeAsync(1000);
    flushSync();
    expect(s.target.querySelector('[role="alert"]')).toBeNull();
    expect(s.submit.disabled).toBe(false);
    s.destroy();
  });

  it('explains a revoked pairing', () => {
    const s = mountScreen(vi.fn(), 'revoked');
    expect(s.target.textContent).toContain('This browser was removed from your computer');
    s.destroy();
  });

  it('has a label for the field and no em dash anywhere in its text', () => {
    const s = mountScreen(vi.fn());
    expect(s.target.querySelector('label[for="pair-code"]')?.textContent).toBe('Pairing code');
    expect(s.target.textContent).not.toContain('\u2014');
    s.destroy();
  });
});

describe('access: unpaired browser, revoked browser, revoked Android shell', () => {
  function setup(opts: { kind?: 'browser' | 'android'; native?: object | null; probe?: () => Promise<boolean>; browserPairing?: boolean } = {}) {
    const { transport, sockets } = fakeTransport();
    const session = new Session({ transport: opts.kind === 'android' ? { ...transport, kind: 'android' } : transport });
    session.start();
    const probe = vi.fn(opts.probe ?? (async () => true));
    const access = createAccess({ session, kind: opts.kind ?? 'browser', browserPairing: opts.browserPairing ?? true, probe, native: opts.native ?? null });
    return { session, sockets, access, probe, ws: () => sockets[sockets.length - 1] as FakeSocket };
  }

  it('asks for a code when the socket is refused but the agent answers HTTP, and stops retrying', async () => {
    vi.useFakeTimers();
    const a = setup();
    a.ws().close(); // closed without ever opening
    await vi.advanceTimersByTimeAsync(0);
    expect(a.probe).toHaveBeenCalled();
    expect(get(a.access.view)).toEqual({ state: 'pair', reason: 'unpaired' });
    await vi.advanceTimersByTimeAsync(30_000);
    expect(a.sockets).toHaveLength(1);
    vi.useRealTimers();
  });

  it('keeps the offline banner path when the agent does not answer', async () => {
    vi.useFakeTimers();
    const a = setup({ probe: async () => false });
    a.ws().close();
    await vi.advanceTimersByTimeAsync(0);
    expect(get(a.access.view)).toEqual({ state: 'ok' });
    await vi.advanceTimersByTimeAsync(600);
    expect(a.sockets).toHaveLength(2);
    vi.useRealTimers();
  });

  it('does not ask for a code after a socket that did open, or when pairing does not apply', async () => {
    vi.useFakeTimers();
    const a = setup();
    a.ws().open();
    a.ws().close();
    await vi.advanceTimersByTimeAsync(0);
    expect(a.probe).not.toHaveBeenCalled();
    const b = setup({ browserPairing: false });
    b.ws().close();
    await vi.advanceTimersByTimeAsync(0);
    expect(b.probe).not.toHaveBeenCalled();
    vi.useRealTimers();
  });

  it('returns to the pairing screen on bye revoked and does not reconnect', async () => {
    vi.useFakeTimers();
    const a = setup();
    a.ws().open();
    a.ws().push({ t: 'bye', reason: 'revoked' });
    a.ws().close();
    await vi.advanceTimersByTimeAsync(30_000);
    expect(get(a.access.view)).toEqual({ state: 'pair', reason: 'revoked' });
    expect(a.sockets).toHaveLength(1);
    expect(a.probe).not.toHaveBeenCalled();
    vi.useRealTimers();
  });

  it('reconnects after pairing again', async () => {
    vi.useFakeTimers();
    const a = setup();
    a.ws().open();
    a.ws().push({ t: 'bye', reason: 'revoked' });
    a.ws().close();
    a.access.paired();
    expect(get(a.access.view)).toEqual({ state: 'ok' });
    expect(a.sockets).toHaveLength(2);
    a.ws().open();
    expect(get(a.session.status)).toBe('online');
    vi.useRealTimers();
  });

  it('keeps reconnecting after other bye reasons', async () => {
    vi.useFakeTimers();
    const a = setup();
    a.ws().open();
    a.ws().push({ t: 'bye', reason: 'update' });
    a.ws().close();
    await vi.advanceTimersByTimeAsync(600);
    expect(a.sockets).toHaveLength(2);
    expect(get(a.access.view)).toEqual({ state: 'ok' });
    vi.useRealTimers();
  });

  it('asks the Android shell to forget the active PC on bye revoked', () => {
    const forgetPc = vi.fn().mockReturnValue(true);
    const pcs = () => JSON.stringify([{ id: 'pc_a', name: 'Other', current: false }, { id: 'pc_b', name: 'MY-PC', current: true }]);
    const a = setup({ kind: 'android', native: { pcs, forgetPc } });
    a.ws().open();
    a.ws().push({ t: 'bye', reason: 'revoked' });
    expect(forgetPc).toHaveBeenCalledTimes(1);
    expect(forgetPc).toHaveBeenCalledWith('pc_b');
    expect(get(a.access.view)).toEqual({ state: 'removed', pcName: 'MY-PC' });
  });

  it('shows the removed state even when the bridge cannot name the PC, and never probes on Android', async () => {
    const forgetPc = vi.fn();
    const a = setup({ kind: 'android', native: { pcs: () => 'not json', forgetPc } });
    a.ws().close();
    await Promise.resolve();
    expect(a.probe).not.toHaveBeenCalled();
    const b = setup({ kind: 'android', native: { pcs: () => 'not json', forgetPc } });
    b.ws().open();
    b.ws().push({ t: 'bye', reason: 'revoked' });
    expect(forgetPc).not.toHaveBeenCalled();
    expect(get(b.access.view)).toEqual({ state: 'removed', pcName: null });
  });
  it('reads the active PC from the bridge JSON', () => {
    expect(activePc({ pcs: () => '[]' })).toBeNull();
    expect(activePc({})).toBeNull();
    expect(activePc({ pcs: () => '[{"id":"x","name":"A","current":true}]' })).toEqual({ id: 'x', name: 'A' });
  });
});

describe('not allowed from a browser', () => {
  it('names the browser limit for not_allowed and hold_required', () => {
    expect(describeActionError(t, 'not_allowed', 'raw', 'browser')).toContain('Not allowed from a browser');
    expect(describeActionError(t, 'hold_required', 'raw', 'browser')).toContain('Not allowed from a browser');
  });
  it('keeps other clients and other codes readable', () => {
    expect(describeActionError(t, 'not_allowed', 'raw', 'android')).toContain('does not allow this action');
    expect(describeActionError(t, 'hold_required', 'raw', 'android')).toContain('hold to confirm');
    expect(describeActionError(t, 'failed', 'The PC said no.', 'browser')).toBe('The PC said no.');
  });
  it('reaches the widget through the session result', async () => {
    const { createWidgetContext } = await import('../widgets/context');
    const { makeDeps } = await import('../widgets/harness');
    const env = makeDeps();
    const ctx = createWidgetContext(env.deps, 'w', { subscribe: () => () => {} }, { subscribe: () => () => {} });
    const p = ctx.act('power.shutdown');
    const sent = env.ws.last('act') as { req: number };
    env.ws.push({ t: 'res', req: sent.req, ok: false, error: { code: 'not_allowed', message: 'dangerous' } });
    const r = await p;
    expect(r.error?.code).toBe('not_allowed');
    expect(r.error?.message).toContain('Not allowed from a browser');
  });
});

describe('wake lock', () => {
  function env(opts: { api?: boolean; visible?: boolean; fail?: boolean } = {}) {
    const listeners = new Map<string, Array<() => void>>();
    const release = vi.fn().mockResolvedValue(undefined);
    const request = vi.fn(async () => {
      if (opts.fail) throw new Error('NotAllowedError');
      return { release };
    });
    const doc = {
      visibilityState: (opts.visible === false ? 'hidden' : 'visible') as DocumentVisibilityState,
      addEventListener: (n: string, fn: () => void) => listeners.set(n, [...(listeners.get(n) ?? []), fn]),
      removeEventListener: (n: string, fn: () => void) => listeners.set(n, (listeners.get(n) ?? []).filter((f) => f !== fn))
    };
    const nav = opts.api === false ? {} : { wakeLock: { request } };
    const fire = (n: string) => (listeners.get(n) ?? []).forEach((f) => f());
    return { doc, nav, request, release, fire, listeners };
  }

  it('is off, and harmless, when the browser has no Wake Lock API (Chromium 80)', () => {
    const e = env({ api: false });
    expect(wakeLockSupported(e.nav)).toBe(false);
    const w = createWakeLock({ nav: e.nav, doc: e.doc as never });
    w.start();
    expect(w.state()).toBe('unsupported');
    expect(e.listeners.size).toBe(0);
    w.stop();
  });

  it('requests a screen lock and asks again when the page becomes visible', async () => {
    const e = env();
    const w = createWakeLock({ nav: e.nav, doc: e.doc as never });
    w.start();
    await Promise.resolve();
    await Promise.resolve();
    expect(e.request).toHaveBeenCalledWith('screen');
    expect(w.state()).toBe('active');
    e.fire('visibilitychange'); // the browser released the lock when hidden; coming back asks again
    await Promise.resolve();
    await Promise.resolve();
    expect(e.request).toHaveBeenCalledTimes(2);
    w.stop();
    expect(e.release).toHaveBeenCalled();
    expect(w.state()).toBe('idle');
  });

  it('does not request while the page is hidden', async () => {
    const e = env({ visible: false });
    createWakeLock({ nav: e.nav, doc: e.doc as never }).start();
    await Promise.resolve();
    expect(e.request).not.toHaveBeenCalled();
  });

  it('reports denied when the browser refuses and retries on the next touch', async () => {
    const e = env({ fail: true });
    const seen: string[] = [];
    const w = createWakeLock({ nav: e.nav, doc: e.doc as never }, (s) => seen.push(s));
    w.start();
    await Promise.resolve();
    await Promise.resolve();
    expect(w.state()).toBe('denied');
    e.fire('pointerdown');
    await Promise.resolve();
    expect(e.request).toHaveBeenCalledTimes(2);
    expect(seen).toEqual(['denied']);
  });

  it('releases a lock that arrives after stop()', async () => {
    const e = env();
    const w = createWakeLock({ nav: e.nav, doc: e.doc as never });
    w.start();
    w.stop();
    await Promise.resolve();
    await Promise.resolve();
    expect(e.release).toHaveBeenCalled();
    expect(w.state()).toBe('idle');
  });
});
