import { describe, expect, it, vi } from 'vitest';
import { applyPatch, TopicStore } from './store';

describe('applyPatch', () => {
  it('merges, replaces arrays and deletes null keys', () => {
    expect(applyPatch({ a: 1, b: { x: 1, y: 2 }, c: [1] }, { b: { x: 5, y: null }, c: [2, 3], a: null })).toEqual({
      b: { x: 5 },
      c: [2, 3]
    });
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
});
