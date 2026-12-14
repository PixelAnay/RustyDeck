import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { get } from '@rustydeck/sdk';
import { browserTransport } from './browser';
import { demoLayout, demoTransport, DemoAgent, makePatch } from './demo';
import { NativeSocket, androidTransport } from './android';
import { PREVIEW_MESSAGE, previewTransport } from './preview';
import { pickTransport } from './index';
import { Session } from '../store/session';
import { applyPatch } from '../store/topics';
import { normalizeLayout } from '../store/layout';
import { registry } from '../widgets/registry';
import { FakeSocket, fakeTransport } from '../store/fake';

describe('browser transport', () => {
  it('uses the page host and picks wss on https', () => {
    expect(browserTransport({ protocol: 'http:', host: '127.0.0.1:7878', search: '' }).kind).toBe('browser');
  });
  it('builds the url and accepts an agent override only for ws and wss', () => {
    const urls: string[] = [];
    class W { constructor(u: string) { urls.push(u); } }
    vi.stubGlobal('WebSocket', W);
    browserTransport({ protocol: 'https:', host: 'pc.local', search: '' }).open();
    browserTransport({ protocol: 'http:', host: 'pc.local', search: '?agent=ws://10.0.0.5:7878/ws' }).open();
    browserTransport({ protocol: 'http:', host: 'pc.local', search: '?agent=javascript:alert(1)' }).open();
    vi.unstubAllGlobals();
    expect(urls).toEqual(['wss://pc.local/ws', 'ws://10.0.0.5:7878/ws', 'ws://pc.local/ws']);
  });
});

describe('transport choice', () => {
  const win = (search: string, native?: object) => ({ location: { search, protocol: 'http:', host: 'x', origin: 'http://x' }, RustyDeckNative: native, addEventListener() {}, parent: null }) as unknown as Window;
  it('prefers the Android shell, then demo, then preview, then browser', async () => {
    expect((await pickTransport(win('', { connect() {}, send() {}, close() {} }))).transport.kind).toBe('android');
    const demo = await pickTransport(win('?demo'));
    expect(demo.transport.kind).toBe('demo');
    expect(demo.demo).toBe(true);
    expect((await pickTransport(win('?preview'))).transport.kind).toBe('preview');
    expect((await pickTransport(win(''))).transport.kind).toBe('browser');
  });
});

describe('transport choice with the native bridge', () => {
  const native = { connect() {}, send() {}, close() {} };
  const win = (search: string) => ({ location: { search, protocol: 'https:', host: 'pc.local:47601', origin: 'https://pc.local:47601' }, RustyDeckNative: native, addEventListener() {}, parent: null }) as unknown as Window;
  it('keeps the Android transport whatever the address says, so the shell never uses the cookie path', async () => {
    for (const search of ['', '?agent=wss://evil.example/ws', '?preview', '?demo']) {
      const picked = await pickTransport(win(search));
      expect(picked.transport.kind, search).toBe('android');
      expect(picked.demo).toBe(false);
    }
  });
  it('opens the native relay and never a WebSocket', async () => {
    const ctor = vi.fn();
    vi.stubGlobal('WebSocket', ctor);
    const w = win('');
    (w as unknown as { __rdOpen?: unknown }).__rdOpen = undefined;
    const picked = await pickTransport(w);
    picked.transport.open();
    vi.unstubAllGlobals();
    expect(ctor).not.toHaveBeenCalled();
  });
});

describe('native socket', () => {
  it('relays through the bridge and reports open, messages and close', () => {
    const bridge = { connect: vi.fn(), send: vi.fn(), close: vi.fn() };
    const w = {} as Window;
    const s = new NativeSocket(bridge, w);
    const seen: string[] = [];
    s.onopen = () => seen.push('open');
    s.onmessage = (e) => seen.push(String(e.data));
    s.onclose = () => seen.push('close');
    expect(bridge.connect).toHaveBeenCalled();
    w.__rdOpen?.();
    expect(s.readyState).toBe(1);
    w.__rdMessage?.('{"t":"x"}');
    s.send('{"t":"hello"}');
    expect(bridge.send).toHaveBeenCalledWith('{"t":"hello"}');
    w.__rdClose?.();
    expect(seen).toEqual(['open', '{"t":"x"}', 'close']);
    expect(androidTransport(bridge).kind).toBe('android');
  });
});

describe('demo agent', () => {
  it('sends a snap with revision 1 and patches only what changed', () => {
    const out: Array<Record<string, unknown>> = [];
    const agent = new DemoAgent((m) => out.push(m as Record<string, unknown>));
    agent.subscribe('sys.cpu');
    expect(out[0]).toMatchObject({ t: 'snap', topic: 'sys.cpu', rev: 1 });
    agent.advance();
    const patch = out[1]!;
    expect(patch).toMatchObject({ t: 'patch', topic: 'sys.cpu', base: 1, rev: 2 });
    expect(applyPatch((out[0] as { data: unknown }).data, patch.data)).toEqual(agent.value('sys.cpu'));
  });
  it('is quiet for topics whose value did not change', () => {
    const out: unknown[] = [];
    const agent = new DemoAgent((m) => out.push(m));
    agent.subscribe('weather.now');
    agent.advance();
    agent.advance();
    expect(out).toHaveLength(1);
  });
  it('says gone for a topic it does not have', () => {
    const out: unknown[] = [];
    new DemoAgent((m) => out.push(m)).subscribe('nope');
    expect(out).toEqual([{ t: 'gone', topic: 'nope', reason: 'not_supported' }]);
  });
  it('runs media and volume actions and refuses unknown ones', () => {
    const agent = new DemoAgent(() => {});
    expect(agent.act('audio.master.set', { value: 150 }).ok).toBe(true);
    expect((agent.value('audio.master') as { volume: number }).volume).toBe(100);
    agent.act('media.playPause', undefined);
    expect((agent.value('media.now') as { playing: boolean }).playing).toBe(false);
    expect(agent.act('rm.rf', {})).toMatchObject({ ok: false, error: { code: 'not_available' } });
  });
  it('makePatch deletes missing keys and replaces arrays', () => {
    expect(makePatch({ a: 1, b: 2, c: [1] }, { a: 1, c: [1, 2] })).toEqual({ b: null, c: [1, 2] });
  });
  it('ships a layout that uses only widget types the panel has', () => {
    const l = normalizeLayout(demoLayout())!;
    expect(l.pages.length).toBe(2);
    for (const w of l.pages.flatMap((p) => p.widgets)) expect(registry.has(w.type), w.type).toBe(true);
  });
});

describe('demo through a session', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  it('connects, delivers a topic and keeps it updating while subscribed', async () => {
    const session = new Session({ transport: demoTransport(1000) });
    session.start();
    await vi.advanceTimersByTimeAsync(5);
    expect(get(session.status)).toBe('online');
    const seen: number[] = [];
    const off = session.topic<{ usage: number }>('sys.cpu').subscribe((s) => s.value && seen.push(s.value.usage));
    await vi.advanceTimersByTimeAsync(3500);
    off();
    expect(seen.length).toBeGreaterThanOrEqual(3);
    expect(new Set(seen).size).toBeGreaterThan(1);
    session.stop();
  });
});

describe('preview transport', () => {
  function setup(origin = 'http://localhost') {
    const { transport, sockets } = fakeTransport();
    const listeners: Array<(e: MessageEvent) => void> = [];
    const win = {
      location: { origin },
      parent: { postMessage: vi.fn() },
      addEventListener: (_: string, fn: (e: MessageEvent) => void) => listeners.push(fn),
      removeEventListener: () => {}
    } as unknown as Window;
    const socket = previewTransport(transport, win).open();
    const got: Array<{ topic?: string; data?: unknown }> = [];
    socket.onmessage = (e) => got.push(JSON.parse(String(e.data)));
    const post = (data: unknown, o = origin) => listeners.forEach((l) => l({ origin: o, data } as MessageEvent));
    return { socket, inner: sockets[0] as FakeSocket, got, post, win };
  }
  it('tells the editor it is ready', () => {
    const { win } = setup();
    expect((win.parent.postMessage as ReturnType<typeof vi.fn>)).toHaveBeenCalledWith({ type: 'rustydeck.preview.ready' }, 'http://localhost');
  });
  it('turns an editor message into a layout snapshot and drops the agent layout', () => {
    const { inner, got, post } = setup();
    inner.push({ t: 'snap', topic: 'layout', rev: 1, data: { pages: [] } });
    inner.push({ t: 'snap', topic: 'sys.cpu', rev: 1, data: { usage: 1 } });
    post({ type: PREVIEW_MESSAGE, layout: { pages: [{ id: 'draft' }] } });
    expect(got.map((g) => g.topic)).toEqual(['sys.cpu', 'layout']);
    expect(got[1]?.data).toEqual({ pages: [{ id: 'draft' }] });
  });
  it('ignores messages from another origin and malformed ones', () => {
    const { got, post } = setup();
    post({ type: PREVIEW_MESSAGE, layout: { pages: [] } }, 'http://evil.example');
    post({ type: 'other' });
    post(null);
    expect(got).toEqual([]);
  });
});