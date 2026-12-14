import { describe, expect, it } from 'vitest';
import { HubClient, applyMergePatch, type SocketLike, type TopicView } from './hub';

class FakeSocket implements SocketLike {
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  sent: Array<Record<string, unknown>> = [];
  closed = false;
  send(data: string): void {
    this.sent.push(JSON.parse(data) as Record<string, unknown>);
  }
  close(): void {
    this.closed = true;
  }
  open(): void {
    this.onopen?.();
  }
  push(msg: unknown): void {
    this.onmessage?.({ data: JSON.stringify(msg) });
  }
}

function rig() {
  const sockets: FakeSocket[] = [];
  const timers: Array<{ fn: () => void; ms: number; id: number; live: boolean }> = [];
  const client = new HubClient(
    () => {
      const s = new FakeSocket();
      sockets.push(s);
      return s;
    },
    {
      set: (fn, ms) => {
        const id = timers.length + 1;
        timers.push({ fn, ms, id, live: true });
        return id;
      },
      clear: (id) => {
        const t = timers.find((x) => x.id === id);
        if (t) t.live = false;
      }
    }
  );
  return { client, sockets, timers };
}

describe('applyMergePatch', () => {
  it('merges objects, replaces arrays and deletes on null', () => {
    expect(applyMergePatch({ a: 1, b: { c: 2, d: 3 } }, { b: { c: null, e: 4 } })).toEqual({ a: 1, b: { d: 3, e: 4 } });
    expect(applyMergePatch([1, 2], [3])).toEqual([3]);
    expect(applyMergePatch({ a: 1 }, 5)).toBe(5);
  });

  it('never writes prototype keys and does not mutate its input', () => {
    const target = { a: 1 };
    const out = applyMergePatch(target, JSON.parse('{"__proto__":{"x":1},"b":2}')) as Record<string, unknown>;
    expect(out.b).toBe(2);
    expect(({} as Record<string, unknown>).x).toBeUndefined();
    expect(target).toEqual({ a: 1 });
  });
});

describe('HubClient', () => {
  it('says hello, subscribes and shows the snapshot', () => {
    const { client, sockets } = rig();
    const views: TopicView[] = [];
    client.watch('devices.usb', (v) => views.push(v));
    expect(views[0]).toEqual({ status: 'connecting', data: undefined, gone: null });
    const s = sockets[0]!;
    s.open();
    expect(s.sent[0]).toMatchObject({ t: 'hello', proto: 1, client: { kind: 'editor' } });
    expect(s.sent[1]).toEqual({ t: 'sub', topics: [{ topic: 'devices.usb' }] });
    s.push({ t: 'snap', topic: 'devices.usb', rev: 1, data: [{ serial: 'A' }] });
    expect(views.at(-1)).toEqual({ status: 'live', data: [{ serial: 'A' }], gone: null });
  });

  it('applies a patch that continues the revision and asks for a resync on a gap', () => {
    const { client, sockets } = rig();
    let last: TopicView | undefined;
    client.watch('t', (v) => (last = v));
    const s = sockets[0]!;
    s.open();
    s.push({ t: 'snap', topic: 't', rev: 1, data: { a: 1 } });
    s.push({ t: 'patch', topic: 't', base: 1, rev: 2, data: { b: 2 } });
    expect(last?.data).toEqual({ a: 1, b: 2 });
    s.push({ t: 'patch', topic: 't', base: 5, rev: 6, data: { c: 3 } });
    expect(last?.data).toEqual({ a: 1, b: 2 });
    expect(s.sent.at(-1)).toEqual({ t: 'resync', topic: 't' });
    // A patch before any snapshot also asks for one.
    s.push({ t: 'patch', topic: 'other', base: 1, rev: 2, data: {} });
    expect(s.sent.at(-1)).toEqual({ t: 'resync', topic: 't' });
  });

  it('reports a dropped topic and ignores garbage', () => {
    const { client, sockets } = rig();
    let last: TopicView | undefined;
    client.watch('t', (v) => (last = v));
    const s = sockets[0]!;
    s.open();
    s.onmessage?.({ data: 'not json' });
    s.onmessage?.({ data: 42 });
    s.push({ t: 'snap', topic: 'unwatched', rev: 1, data: 1 });
    expect(last?.data).toBeUndefined();
    s.push({ t: 'gone', topic: 't', reason: 'not_supported' });
    expect(last).toMatchObject({ data: undefined, gone: 'not_supported' });
  });

  it('reconnects with backoff while watched and keeps the old data visible', () => {
    const { client, sockets, timers } = rig();
    let last: TopicView | undefined;
    client.watch('t', (v) => (last = v));
    sockets[0]!.open();
    sockets[0]!.push({ t: 'snap', topic: 't', rev: 1, data: [1] });
    sockets[0]!.onclose?.();
    expect(last).toMatchObject({ status: 'reconnecting', data: [1] });
    expect(timers.at(-1)?.ms).toBe(500);
    timers.at(-1)?.fn();
    expect(sockets).toHaveLength(2);
    sockets[1]!.onerror?.();
    expect(timers.at(-1)?.ms).toBe(1000);
    timers.at(-1)?.fn();
    sockets[2]!.open();
    expect(last?.status).toBe('live');
    expect(sockets[2]!.sent[1]).toEqual({ t: 'sub', topics: [{ topic: 't' }] });
  });

  it('closes the socket and stops retrying when the last watcher leaves', () => {
    const { client, sockets, timers } = rig();
    const stop = client.watch('t', () => {});
    sockets[0]!.open();
    stop();
    expect(sockets[0]!.closed).toBe(true);
    const again = client.watch('t', () => {});
    sockets[1]!.onclose?.();
    again();
    expect(timers.filter((t) => t.live)).toHaveLength(0);
  });

  it('subscribes to a second topic on the open socket and unsubscribes when it is dropped', () => {
    const { client, sockets } = rig();
    client.watch('a', () => {});
    sockets[0]!.open();
    const stopB = client.watch('b', () => {});
    expect(sockets[0]!.sent.at(-1)).toEqual({ t: 'sub', topics: [{ topic: 'b' }] });
    stopB();
    expect(sockets[0]!.sent.at(-1)).toEqual({ t: 'unsub', topics: ['b'] });
  });
});

describe('HubClient.act', () => {
  it('opens the socket, sends the action once connected and resolves with the agent reply', async () => {
    const { client, sockets } = rig();
    const done = client.act('sc_mute', { value: 3 });
    expect(sockets).toHaveLength(1);
    sockets[0]!.open();
    const sent = sockets[0]!.sent.find((m) => m.t === 'act');
    expect(sent).toMatchObject({ t: 'act', action: 'sc_mute', args: { value: 3 } });
    sockets[0]!.push({ t: 'res', req: sent!.req, ok: true });
    expect(await done).toEqual({ ok: true, data: undefined });
    expect(sockets[0]!.closed).toBe(true);
  });

  it('reports the code the agent refused with', async () => {
    const { client, sockets } = rig();
    const done = client.act('sc_x');
    sockets[0]!.open();
    const sent = sockets[0]!.sent.find((m) => m.t === 'act')!;
    sockets[0]!.push({ t: 'res', req: sent.req, ok: false, error: { code: 'not_allowed', message: 'No.' } });
    expect(await done).toEqual({ ok: false, code: 'not_allowed', message: 'No.' });
  });

  it('answers unreachable when the socket drops and timeout when no reply comes', async () => {
    const a = rig();
    const lost = a.client.act('sc_x');
    a.sockets[0]!.open();
    a.sockets[0]!.onclose?.();
    expect(await lost).toMatchObject({ ok: false, code: 'unreachable' });
    const b = rig();
    const slow = b.client.act('sc_x', undefined, 50);
    b.sockets[0]!.open();
    b.timers.find((t) => t.ms === 50)!.fn();
    expect(await slow).toMatchObject({ ok: false, code: 'timeout' });
  });

  it('keeps a watched socket open after the action finishes', async () => {
    const { client, sockets } = rig();
    client.watch('a', () => {});
    sockets[0]!.open();
    const done = client.act('sc_x');
    const sent = sockets[0]!.sent.find((m) => m.t === 'act')!;
    sockets[0]!.push({ t: 'res', req: sent.req, ok: true });
    await done;
    expect(sockets[0]!.closed).toBe(false);
  });
});
