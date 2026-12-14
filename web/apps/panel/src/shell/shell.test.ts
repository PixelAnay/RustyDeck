import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { createIdleReturn, dampAtEdge, decideSwipe } from './gesture';
import { indexOfPage, normalizeLayout, orientationOf, placePage } from '../store/layout';

describe('decideSwipe', () => {
  it('commits on a long drag, left means next', () => {
    expect(decideSwipe(-300, 400, 1000)).toBe(-1);
    expect(decideSwipe(300, 400, 1000)).toBe(1);
  });
  it('settles back on a short slow drag', () => {
    expect(decideSwipe(-60, 600, 1000)).toBe(0);
    expect(decideSwipe(-30, 600, 300)).toBe(0);
  });
  it('commits on a quick flick', () => {
    expect(decideSwipe(-50, 80, 1000)).toBe(-1);
    expect(decideSwipe(-10, 5, 1000)).toBe(0);
  });
  it('damps a drag past the first or last page', () => {
    expect(dampAtEdge(100, 0, 3)).toBe(25);
    expect(dampAtEdge(-100, 2, 3)).toBe(-25);
    expect(dampAtEdge(-100, 0, 3)).toBe(-100);
  });
});

describe('idle return', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());
  it('goes home after the timeout and restarts on activity', () => {
    let page = 2;
    const goHome = vi.fn(() => (page = 0));
    const idle = createIdleReturn({ timeoutSec: () => 10, isHome: () => page === 0, goHome });
    idle.poke();
    vi.advanceTimersByTime(9_000);
    idle.poke();
    vi.advanceTimersByTime(9_000);
    expect(goHome).not.toHaveBeenCalled();
    vi.advanceTimersByTime(1_001);
    expect(goHome).toHaveBeenCalledTimes(1);
  });
  it('does nothing at home or when the timeout is 0', () => {
    const goHome = vi.fn();
    createIdleReturn({ timeoutSec: () => 10, isHome: () => true, goHome }).poke();
    createIdleReturn({ timeoutSec: () => 0, isHome: () => false, goHome }).poke();
    vi.advanceTimersByTime(60_000);
    expect(goHome).not.toHaveBeenCalled();
  });
  it('stop cancels the timer', () => {
    const goHome = vi.fn();
    const idle = createIdleReturn({ timeoutSec: () => 5, isHome: () => false, goHome });
    idle.poke();
    idle.stop();
    vi.advanceTimersByTime(10_000);
    expect(goHome).not.toHaveBeenCalled();
  });
});

describe('normalizeLayout', () => {
  const legacy = {
    version: 1,
    pages: [{ id: 'home', title: 'Home', widgets: [
      { id: 'clock', type: 'clock', x: 0, y: 0, w: 2, h: 1 },
      { id: 'cpu', type: 'metric', topic: 'sys.cpu', label: 'CPU', x: 2, y: 0, w: 2, h: 1 },
      { id: 'act', type: 'action-grid', x: 3, y: 1, w: 3, h: 1, actions: [{ id: 'media.next', label: 'Next' }] }
    ] }]
  };
  it('reads the early flat format and moves extra fields into options', () => {
    const l = normalizeLayout(legacy)!;
    expect(l.pages[0]!.widgets[1]).toMatchObject({ id: 'cpu', at: { x: 2, y: 0, w: 2, h: 1 }, options: { topic: 'sys.cpu', label: 'CPU' } });
    expect(l.grid).toEqual({ cols: 6, rows: 3 });
    expect(l.idleReturnSec).toBe(60);
  });
  it('reads at/portrait/options and a declared grid', () => {
    const l = normalizeLayout({ grid: { cols: 12, rows: 6 }, idleReturnSec: 0, pages: [{ id: 'a', home: false, widgets: [
      { id: 'w', type: 'note', at: [0, 0, 3, 2], portrait: [0, 0, 6, 2], show: 'portrait', options: { text: 'hi' } }
    ] }, { id: 'b', home: true, idleReturnSec: 5, widgets: [] }] })!;
    expect(l.grid).toEqual({ cols: 12, rows: 6 });
    expect(l.pages[0]!.widgets[0]).toMatchObject({ portrait: { x: 0, y: 0, w: 6, h: 2 }, show: 'portrait', options: { text: 'hi' } });
    expect(l.homeIndex).toBe(1);
    expect(l.pages[1]!.idleReturnSec).toBe(5);
    expect(l.idleReturnSec).toBe(0);
  });
  it('skips broken widgets and duplicate ids instead of failing', () => {
    const l = normalizeLayout({ pages: [{ id: 'a', widgets: [
      { id: 'ok', type: 'clock', x: 0, y: 0, w: 1, h: 1 },
      { id: 'ok', type: 'clock', x: 1, y: 0, w: 1, h: 1 },
      { id: 'no-size', type: 'clock' },
      { id: 'no-type', x: 0, y: 0, w: 1, h: 1 },
      { id: 'neg', type: 'clock', x: -1, y: 0, w: 1, h: 1 },
      'nonsense'
    ] }, 7] })!;
    expect(l.pages).toHaveLength(1);
    expect(l.pages[0]!.widgets.map((w) => w.id)).toEqual(['ok']);
  });
  it('rejects a value that is not a layout', () => {
    expect(normalizeLayout(null)).toBeNull();
    expect(normalizeLayout({ pages: 'x' })).toBeNull();
  });
  it('keeps the current page by id when the layout changes', () => {
    const l = normalizeLayout({ pages: [{ id: 'a' }, { id: 'b' }, { id: 'c' }] })!;
    expect(indexOfPage(l, 'c', 0)).toBe(2);
    expect(indexOfPage(l, 'gone', 5)).toBe(2);
    expect(indexOfPage(l, null, 1)).toBe(1);
  });
  it('places portrait with auto-pack on the turned grid', () => {
    const l = normalizeLayout({ grid: { cols: 12, rows: 6 }, pages: [{ id: 'a', widgets: [
      { id: 'a1', type: 'clock', at: [0, 0, 3, 2] }, { id: 'a2', type: 'clock', at: [3, 0, 3, 2] }
    ] }] })!;
    expect(orientationOf(720, 1520)).toBe('portrait');
    const { placed } = placePage(l.pages[0]!, l, 'portrait');
    expect(placed.map((p) => p.rect)).toEqual([{ x: 0, y: 0, w: 3, h: 2 }, { x: 3, y: 0, w: 3, h: 2 }]);
    expect(placed[0]!.cfg.id).toBe('a1');
  });
});
describe('portrait on the panel', () => {
  const demoLike = { grid: { cols: 12, rows: 6 }, pages: [{ id: 'a', widgets: [
    { id: 'clk', type: 'clock', at: [0, 0, 4, 2] }, { id: 'cpu', type: 'metric', at: [4, 0, 4, 3] }, { id: 'mem', type: 'metric', at: [8, 0, 4, 2] },
    { id: 'np', type: 'now-playing', at: [0, 2, 4, 3] }, { id: 'net', type: 'metric', at: [4, 3, 4, 3] }, { id: 'vol', type: 'volume', at: [8, 2, 4, 2] },
    { id: 'act', type: 'action-grid', at: [8, 4, 4, 2] }, { id: 'ttl', type: 'title', at: [0, 5, 4, 1] }
  ] }] };
  it('fills the full width and places every widget (no dead column, nothing dropped)', () => {
    const l = normalizeLayout(demoLike)!;
    const { placed, overflow, rows } = placePage(l.pages[0]!, l, 'portrait');
    expect(overflow).toEqual([]);
    expect(placed).toHaveLength(8);
    expect(placed.every((p) => p.rect.x === 0 && p.rect.w === 6)).toBe(true);
    expect(rows).toBeGreaterThan(12);
  });
});

describe('hidden pages', () => {
  const raw = { pages: [{ id: 'a' }, { id: 'b', hidden: true }, { id: 'c', home: true }] };
  it('skips hidden pages, so swipe, dots and overview never see them', () => {
    const l = normalizeLayout(raw)!;
    expect(l.pages.map((p) => p.id)).toEqual(['a', 'c']);
    expect(l.homeIndex).toBe(1);
  });
  it('keeps them for the editor preview', () => {
    expect(normalizeLayout(raw, { keepHidden: true })!.pages.map((p) => p.id)).toEqual(['a', 'b', 'c']);
  });
});
