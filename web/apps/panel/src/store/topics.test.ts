import { describe, expect, it, vi } from 'vitest';
import { applyPatch, TopicStore } from './topics';

describe('applyPatch', () => {
  it('merges, replaces arrays and deletes null keys', () => {
    expect(applyPatch({ a: 1, b: { x: 1, y: 2 }, c: [1] }, { b: { x: 5, y: null }, c: [2, 3], a: null })).toEqual({ b: { x: 5 }, c: [2, 3] });
  });
  it('does not mutate its input', () => {
    const a = { b: { x: 1 } };
    applyPatch(a, { b: { x: 2 } });
    expect(a).toEqual({ b: { x: 1 } });
  });
  it('ignores prototype-polluting keys', () => {
    const patch = JSON.parse('{"__proto__":{"polluted":true},"constructor":{"x":1},"ok":1}');
    const out = applyPatch({}, patch) as Record<string, unknown>;
    expect(out).toEqual({ ok: 1 });
    expect(({} as Record<string, unknown>).polluted).toBeUndefined();
  });
  it('replaces a scalar with an object and back', () => {
    expect(applyPatch({ a: 1 }, { a: { b: 2 } })).toEqual({ a: { b: 2 } });
    expect(applyPatch({ a: { b: 2 } }, { a: 3 })).toEqual({ a: 3 });
  });
});

describe('TopicStore', () => {
  it('applies a snap then a matching patch', () => {
    const s = new TopicStore(() => {});
    s.handle({ t: 'snap', topic: 'sys.cpu', rev: 1, data: { usage: 1 } });
    s.handle({ t: 'patch', topic: 'sys.cpu', base: 1, rev: 2, data: { usage: 2 } });
    expect(s.topics.get('sys.cpu')).toEqual({ rev: 2, data: { usage: 2 } });
  });
  it('asks for a resync on a revision gap and keeps the old value', () => {
    const resync = vi.fn();
    const s = new TopicStore(resync);
    s.handle({ t: 'snap', topic: 't', rev: 1, data: { a: 1 } });
    s.handle({ t: 'patch', topic: 't', base: 5, rev: 6, data: { a: 2 } });
    expect(resync).toHaveBeenCalledWith('t');
    expect(s.topics.get('t')?.data).toEqual({ a: 1 });
  });
  it('asks only once per gap and drops patches until the snap arrives', () => {
    const resync = vi.fn();
    const s = new TopicStore(resync);
    s.handle({ t: 'snap', topic: 't', rev: 1, data: { a: 1 } });
    s.handle({ t: 'patch', topic: 't', base: 5, rev: 6, data: { a: 2 } });
    s.handle({ t: 'patch', topic: 't', base: 6, rev: 7, data: { a: 3 } });
    expect(resync).toHaveBeenCalledTimes(1);
    expect(s.handle({ t: 'snap', topic: 't', rev: 7, data: { a: 3 } })).toBe('t');
    expect(s.handle({ t: 'patch', topic: 't', base: 7, rev: 8, data: { a: 4 } })).toBe('t');
    expect(s.topics.get('t')?.data).toEqual({ a: 4 });
  });
  it('asks for a snap when a patch arrives for an unknown topic', () => {
    const resync = vi.fn();
    const s = new TopicStore(resync);
    expect(s.handle({ t: 'patch', topic: 'x', base: 1, rev: 2, data: {} })).toBeNull();
    expect(resync).toHaveBeenCalledWith('x');
  });
  it('ignores a duplicate or old patch without a resync', () => {
    const resync = vi.fn();
    const s = new TopicStore(resync);
    s.handle({ t: 'snap', topic: 't', rev: 5, data: { a: 1 } });
    expect(s.handle({ t: 'patch', topic: 't', base: 3, rev: 4, data: { a: 9 } })).toBeNull();
    expect(s.handle({ t: 'patch', topic: 't', base: 4, rev: 5, data: { a: 9 } })).toBeNull();
    expect(resync).not.toHaveBeenCalled();
    expect(s.topics.get('t')?.data).toEqual({ a: 1 });
  });
  it('accepts a snap with a lower revision (agent restarted)', () => {
    const s = new TopicStore(() => {});
    s.handle({ t: 'snap', topic: 't', rev: 50, data: { a: 1 } });
    s.handle({ t: 'snap', topic: 't', rev: 1, data: { a: 2 } });
    expect(s.topics.get('t')).toEqual({ rev: 1, data: { a: 2 } });
  });
  it('ignores malformed messages', () => {
    const s = new TopicStore(() => {});
    expect(s.handle({ t: 'snap', topic: 't', rev: 'x', data: 1 } as never)).toBeNull();
    expect(s.handle({ t: 'patch', topic: 't', base: 1, rev: -1, data: 1 } as never)).toBeNull();
    expect(s.topics.size).toBe(0);
  });
  it('tracks gone topics, keeps the last value, and clears gone on the next snap', () => {
    const s = new TopicStore(() => {});
    s.handle({ t: 'snap', topic: 't', rev: 1, data: { a: 1 } });
    s.handle({ t: 'gone', topic: 't', reason: 'error' });
    expect(s.state('t').status).toBe('stale');
    s.handle({ t: 'snap', topic: 't', rev: 2, data: { a: 2 } });
    expect(s.state('t').status).toBe('live');
    s.handle({ t: 'gone', topic: 'u', reason: 'needs_setup' });
    expect(s.state('u')).toMatchObject({ status: 'unavailable', reason: 'needs_setup' });
  });
  it('notifies listeners and stops after unlisten', () => {
    const s = new TopicStore(() => {});
    const fn = vi.fn();
    const off = s.listen('t', fn);
    s.handle({ t: 'snap', topic: 't', rev: 1, data: 1 });
    off();
    s.handle({ t: 'snap', topic: 't', rev: 2, data: 2 });
    expect(fn).toHaveBeenCalledTimes(1);
  });
  it('forget returns the topic to loading', () => {
    const s = new TopicStore(() => {});
    s.handle({ t: 'snap', topic: 't', rev: 1, data: 1 });
    s.forget('t');
    expect(s.state('t').status).toBe('loading');
  });
  it('stamps arrival time with the injected clock', () => {
    const s = new TopicStore(() => {}, () => 42);
    s.handle({ t: 'snap', topic: 't', rev: 1, data: 1 });
    expect(s.state('t').updatedAt).toBe(42);
  });
});
