import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { RevisionConflictError, type Versioned } from './api';
import { addWidget, parseLayout, serializeLayout, type EDoc } from './layout';
import { LayoutSync, type SaveState } from './sync';

const doc = (): EDoc => parseLayout({ grid: { cols: 12, rows: 6 }, pages: [{ id: 'a', title: 'A', widgets: [] }] });
const withWidget = (d: EDoc, type: string): EDoc => addWidget(d, 'a', type, { w: 2, h: 2 })?.doc ?? d;

function setup(put: (data: Record<string, unknown>, rev: string) => Promise<Versioned<unknown>>, fetchCurrent?: () => Promise<Versioned<unknown>>) {
  const states: SaveState[] = [];
  const saved: string[] = [];
  const sync = new LayoutSync(
    {
      put,
      fetchCurrent: fetchCurrent ?? (() => Promise.reject(new Error('unused'))),
      onState: (s) => states.push(s),
      onSaved: (_d, rev) => saved.push(rev)
    },
    'r1'
  );
  return { sync, states, saved };
}

beforeEach(() => vi.useFakeTimers());
afterEach(() => vi.useRealTimers());

describe('debounced saving', () => {
  it('waits 300 ms and writes only the newest document once', async () => {
    const put = vi.fn(async (_d: Record<string, unknown>, rev: string) => ({ revision: rev + '+', data: null }));
    const { sync, states } = setup(put);
    sync.schedule(withWidget(doc(), 'clock'));
    await vi.advanceTimersByTimeAsync(200);
    sync.schedule(withWidget(doc(), 'metric'));
    await vi.advanceTimersByTimeAsync(299);
    expect(put).not.toHaveBeenCalled();
    await vi.advanceTimersByTimeAsync(2);
    expect(put).toHaveBeenCalledTimes(1);
    const body = put.mock.calls[0]?.[0] as { pages: Array<{ widgets: Array<{ type: string }> }> };
    expect(body.pages[0]?.widgets[0]?.type).toBe('metric');
    expect(put.mock.calls[0]?.[1]).toBe('r1');
    expect(states).toEqual(['pending', 'saving', 'saved']);
    expect(sync.currentRevision).toBe('r1+');
  });

  it('writes an edit made during a save right after it, with the new revision', async () => {
    let release: (v: Versioned<unknown>) => void = () => {};
    const calls: string[] = [];
    const put = vi.fn((_d: Record<string, unknown>, rev: string) => {
      calls.push(rev);
      return calls.length === 1 ? new Promise<Versioned<unknown>>((r) => (release = r)) : Promise.resolve({ revision: 'r3', data: null });
    });
    const { sync } = setup(put);
    sync.schedule(withWidget(doc(), 'clock'));
    await vi.advanceTimersByTimeAsync(300);
    sync.schedule(withWidget(doc(), 'metric'));
    release({ revision: 'r2', data: null });
    await vi.advanceTimersByTimeAsync(400);
    expect(calls).toEqual(['r1', 'r2']);
    expect(sync.currentRevision).toBe('r3');
    expect(sync.current).toBe('saved');
  });

  it('reports an error, keeps the edit and writes it again on retry', async () => {
    const put = vi.fn().mockRejectedValueOnce(new Error('offline')).mockResolvedValueOnce({ revision: 'r2', data: null });
    const { sync } = setup(put);
    sync.schedule(doc());
    await vi.advanceTimersByTimeAsync(300);
    expect(sync.current).toBe('error');
    await sync.flush();
    expect(sync.current).toBe('saved');
    expect(put).toHaveBeenCalledTimes(2);
  });
});

describe('409 conflicts', () => {
  const theirsData = { schema: 1, grid: { cols: 12, rows: 6 }, pages: [{ id: 'a', title: 'Theirs', widgets: [] }] };

  it('adopts the new revision silently when the agent already holds the same content', async () => {
    const mine = doc();
    const put = vi.fn().mockRejectedValue(new RevisionConflictError('c', { revision: 'r9', data: serializeLayout(mine) }));
    const { sync, saved } = setup(put);
    sync.schedule(mine);
    await vi.advanceTimersByTimeAsync(300);
    expect(sync.current).toBe('saved');
    expect(sync.currentRevision).toBe('r9');
    expect(saved).toEqual([]);
  });

  it('stops and asks when the content differs, and writes nothing more until the user chooses', async () => {
    const put = vi.fn().mockRejectedValue(new RevisionConflictError('c', { revision: 'r9', data: theirsData }));
    const { sync, states } = setup(put);
    sync.schedule(withWidget(doc(), 'clock'));
    await vi.advanceTimersByTimeAsync(300);
    expect(sync.current).toBe('conflict');
    expect(sync.theirs?.revision).toBe('r9');
    sync.schedule(withWidget(doc(), 'metric'));
    await vi.advanceTimersByTimeAsync(1000);
    expect(put).toHaveBeenCalledTimes(1);
    expect(states.at(-1)).toBe('conflict');
  });

  it('"keep mine" writes the latest edit on top of their revision', async () => {
    const put = vi
      .fn()
      .mockRejectedValueOnce(new RevisionConflictError('c', { revision: 'r9', data: theirsData }))
      .mockResolvedValueOnce({ revision: 'r10', data: null });
    const { sync } = setup(put);
    sync.schedule(withWidget(doc(), 'clock'));
    await vi.advanceTimersByTimeAsync(300);
    sync.schedule(withWidget(doc(), 'metric'));
    await sync.keepMine();
    expect(put).toHaveBeenLastCalledWith(expect.anything(), 'r9');
    const body = put.mock.calls[1]?.[0] as { pages: Array<{ widgets: Array<{ type: string }> }> };
    expect(body.pages[0]?.widgets[0]?.type).toBe('metric');
    expect(sync.current).toBe('saved');
    expect(sync.currentRevision).toBe('r10');
  });

  it('"use theirs" hands back their copy, takes their revision and drops our pending edit', async () => {
    const put = vi.fn().mockRejectedValue(new RevisionConflictError('c', { revision: 'r9', data: theirsData }));
    const { sync } = setup(put);
    sync.schedule(withWidget(doc(), 'clock'));
    await vi.advanceTimersByTimeAsync(300);
    const taken = sync.takeTheirs();
    expect(taken?.data).toEqual(theirsData);
    expect(sync.currentRevision).toBe('r9');
    expect(sync.current).toBe('saved');
    await sync.flush();
    expect(put).toHaveBeenCalledTimes(1);
  });

  it('fetches the current copy when the 409 carries none', async () => {
    const put = vi.fn().mockRejectedValue(new RevisionConflictError('c', null));
    const fetchCurrent = vi.fn().mockResolvedValue({ revision: 'r5', data: theirsData });
    const { sync } = setup(put, fetchCurrent);
    sync.schedule(withWidget(doc(), 'clock'));
    await vi.advanceTimersByTimeAsync(300);
    expect(fetchCurrent).toHaveBeenCalledTimes(1);
    expect(sync.current).toBe('conflict');
    expect(sync.theirs?.revision).toBe('r5');
  });
});
