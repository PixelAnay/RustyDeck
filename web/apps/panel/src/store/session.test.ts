import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { get } from '@rustydeck/sdk';
import { Session } from './session';
import { fakeTransport } from './fake';

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

function setup() {
  const { transport, sockets } = fakeTransport();
  const session = new Session({ transport, graceMs: 10_000, actTimeoutMs: 1000 });
  session.start();
  const ws = () => sockets[sockets.length - 1]!;
  return { session, sockets, ws };
}

describe('Session subscriptions', () => {
  it('says hello, then subscribes to topics retained before and after the socket opened', () => {
    const { session, ws } = setup();
    session.retain('layout');
    ws().open();
    session.retain('sys.cpu', 1000);
    expect(ws().types()).toEqual(['hello', 'sub', 'sub']);
    expect(ws().sent[1]).toEqual({ t: 'sub', topics: [{ topic: 'layout' }] });
    expect(ws().sent[2]).toEqual({ t: 'sub', topics: [{ topic: 'sys.cpu', every: 1000 }] });
    expect(get(session.status)).toBe('online');
  });

  it('reference counts and unsubscribes only after the grace period', () => {
    const { session, ws } = setup();
    ws().open();
    const a = session.retain('sys.cpu');
    const b = session.retain('sys.cpu');
    expect(ws().types().filter((t) => t === 'sub')).toHaveLength(1);
    a();
    b();
    vi.advanceTimersByTime(9_999);
    expect(ws().types()).not.toContain('unsub');
    vi.advanceTimersByTime(2);
    expect(ws().last('unsub')).toEqual({ t: 'unsub', topics: ['sys.cpu'] });
    expect(session.subscribed()).toEqual([]);
  });

  it('keeps the topic when a widget comes back inside the grace period', () => {
    const { session, ws } = setup();
    ws().open();
    session.retain('sys.cpu')();
    vi.advanceTimersByTime(5_000);
    session.retain('sys.cpu');
    vi.advanceTimersByTime(20_000);
    expect(ws().types()).not.toContain('unsub');
    expect(ws().types().filter((t) => t === 'sub')).toHaveLength(1);
  });

  it('release is idempotent', () => {
    const { session, ws } = setup();
    ws().open();
    const keep = session.retain('t');
    const r = session.retain('t');
    r();
    r();
    vi.advanceTimersByTime(60_000);
    expect(ws().types()).not.toContain('unsub');
    keep();
  });

  it('subscribes the topic readable on first subscriber and releases on the last', () => {
    const { session, ws } = setup();
    ws().open();
    const r = session.topic<{ usage: number }>('sys.cpu');
    expect(get(session.topic('sys.cpu')).status).toBe('loading');
    const seen: string[] = [];
    const off = r.subscribe((s) => seen.push(s.status));
    expect(ws().last('sub')).toEqual({ t: 'sub', topics: [{ topic: 'sys.cpu' }] });
    ws().push({ t: 'snap', topic: 'sys.cpu', rev: 1, data: { usage: 5 } });
    expect(seen[seen.length - 1]).toBe('live');
    off();
    vi.advanceTimersByTime(11_000);
    expect(ws().last('unsub')).toEqual({ t: 'unsub', topics: ['sys.cpu'] });
    expect(session.store.state('sys.cpu').status).toBe('loading');
  });

  it('asks for a resync when a patch skips a revision', () => {
    const { session, ws } = setup();
    ws().open();
    session.retain('t');
    ws().push({ t: 'snap', topic: 't', rev: 1, data: { a: 1 } });
    ws().push({ t: 'patch', topic: 't', base: 4, rev: 5, data: { a: 2 } });
    expect(ws().last('resync')).toEqual({ t: 'resync', topic: 't' });
  });

  it('pauses to layout only and resumes', () => {
    const { session, ws } = setup();
    ws().open();
    session.retain('layout');
    session.retain('sys.cpu');
    session.setPaused(true);
    expect(ws().last('unsub')).toEqual({ t: 'unsub', topics: ['sys.cpu'] });
    expect(session.subscribed()).toEqual(['layout']);
    session.setPaused(false);
    expect(ws().last('sub')).toEqual({ t: 'sub', topics: [{ topic: 'sys.cpu' }] });
  });
});

describe('Session connection', () => {
  it('reconnects with doubling backoff, resubscribes, and remembers when it last heard from the PC', () => {
    const { session, sockets, ws } = setup();
    session.retain('sys.cpu');
    ws().open();
    vi.setSystemTime(5_000);
    ws().push({ t: 'snap', topic: 'sys.cpu', rev: 1, data: 1 });
    ws().close();
    expect(get(session.status)).toBe('offline');
    expect(get(session.lastSeen)).toBe(5_000);
    vi.advanceTimersByTime(499);
    expect(sockets).toHaveLength(1);
    vi.advanceTimersByTime(1);
    expect(sockets).toHaveLength(2);
    ws().close();
    vi.advanceTimersByTime(999);
    expect(sockets).toHaveLength(2);
    vi.advanceTimersByTime(1);
    expect(sockets).toHaveLength(3);
    ws().open();
    expect(ws().types()).toEqual(['hello', 'sub']);
    expect(get(session.status)).toBe('online');
    // The old value stays visible until the new snap replaces it.
    expect(session.store.state('sys.cpu').status).toBe('live');
  });

  it('closes a silent socket after 40 s', () => {
    const { session, ws } = setup();
    ws().open();
    vi.advanceTimersByTime(39_000);
    expect(get(session.status)).toBe('online');
    vi.advanceTimersByTime(1_500);
    expect(get(session.status)).toBe('offline');
  });

  it('does not reconnect after stop', () => {
    const { session, sockets } = setup();
    session.stop();
    vi.advanceTimersByTime(60_000);
    expect(sockets).toHaveLength(1);
  });
});

describe('Session actions', () => {
  it('resolves on res with the same request id', async () => {
    const { session, ws } = setup();
    ws().open();
    const p = session.act('media.playPause');
    const req = ws().last('act')!.req as number;
    ws().push({ t: 'res', req, ok: true });
    expect(await p).toEqual({ ok: true });
  });

  it('passes args and returns the agent error', async () => {
    const { session, ws } = setup();
    ws().open();
    const p = session.act('audio.master.set', { value: 40 });
    const sent = ws().last('act')!;
    expect(sent.args).toEqual({ value: 40 });
    ws().push({ t: 'res', req: sent.req, ok: false, error: { code: 'not_available', message: 'No microphone found.' } });
    expect(await p).toEqual({ ok: false, error: { code: 'not_available', message: 'No microphone found.' } });
  });

  it('times out and fails fast when offline', async () => {
    const { session, ws } = setup();
    expect((await session.act('x')).error?.code).toBe('offline');
    ws().open();
    const p = session.act('x');
    vi.advanceTimersByTime(1_001);
    expect((await p).error?.code).toBe('timeout');
  });

  it('fails pending actions when the connection drops', async () => {
    const { session, ws } = setup();
    ws().open();
    const p = session.act('x');
    ws().close();
    expect((await p).error?.code).toBe('offline');
  });
});

describe('Session topics of the shell', () => {
  it('keeps the live topics subscribed while the screen is off, and drops the widget topics', () => {
    const { session, ws } = setup();
    ws().open();
    for (const t of ['layout', 'events', 'notify', 'approvals', 'pc.locked', 'sys.cpu']) session.retain(t);
    session.setPaused(true);
    expect(session.subscribed().sort()).toEqual(['approvals', 'events', 'layout', 'notify', 'pc.locked']);
    session.setPaused(false);
    expect(session.subscribed()).toContain('sys.cpu');
  });

  it('asks for a fresh snapshot of every subscribed topic on resyncAll', () => {
    const { session, ws } = setup();
    ws().open();
    session.retain('layout');
    session.retain('sys.cpu');
    session.resyncAll();
    expect(ws().sent.filter((m) => m.t === 'resync').map((m) => m.topic)).toEqual(['layout', 'sys.cpu']);
  });
});