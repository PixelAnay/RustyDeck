import { describe, expect, it } from 'vitest';
import { UndoStack } from './undo';

describe('UndoStack', () => {
  it('undoes and redoes in order and clears redo on a new edit', () => {
    const s = new UndoStack(0);
    s.commit(1);
    s.commit(2);
    expect(s.undo()).toBe(1);
    expect(s.undo()).toBe(0);
    expect(s.undo()).toBeNull();
    expect(s.redo()).toBe(1);
    s.commit(5);
    expect(s.canRedo).toBe(false);
    expect(s.value).toBe(5);
  });

  it('ignores a commit that changes nothing', () => {
    const s = new UndoStack({ a: 1 });
    expect(s.commit({ a: 1 }, null, (x, y) => x.a === y.a)).toBe(false);
    expect(s.canUndo).toBe(false);
  });

  it('merges edits with the same key inside the window into one step', () => {
    let now = 0;
    const s = new UndoStack('', { mergeMs: 500, now: () => now });
    s.commit('a', 'type');
    now = 100;
    s.commit('ab', 'type');
    now = 200;
    s.commit('abc', 'type');
    expect(s.depth.undo).toBe(1);
    expect(s.undo()).toBe('');
  });

  it('starts a new step after the window, for another key, or after seal()', () => {
    let now = 0;
    const s = new UndoStack(0, { mergeMs: 500, now: () => now });
    s.commit(1, 'k');
    now = 900;
    s.commit(2, 'k');
    s.commit(3, 'other');
    s.seal();
    s.commit(4, 'other');
    expect(s.depth.undo).toBe(4);
  });

  it('does not merge the first edit into the initial state', () => {
    const s = new UndoStack(0, { now: () => 0 });
    s.commit(1, 'k');
    expect(s.undo()).toBe(0);
  });

  it('keeps at most `limit` steps and resets cleanly', () => {
    const s = new UndoStack(0, { limit: 3 });
    for (let i = 1; i <= 6; i++) s.commit(i);
    expect(s.depth.undo).toBe(3);
    s.reset(9);
    expect(s.value).toBe(9);
    expect(s.canUndo || s.canRedo).toBe(false);
  });
});
