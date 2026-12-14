import { describe, expect, it } from 'vitest';
import { clampRect, findConflicts, findFree, fitGrid, gridFor, inBounds, intersects, isFree, layoutFor, layoutForPanel, portraitSpan, place, visibleIn, type GridItem } from './index';

const L = gridFor('landscape');
const P = gridFor('portrait');

describe('grid sizes', () => {
  it('uses 12 x 6 and 6 x 12, tablets 18 x 8', () => {
    expect(L).toEqual({ cols: 12, rows: 6 });
    expect(P).toEqual({ cols: 6, rows: 12 });
    expect(gridFor('landscape', true)).toEqual({ cols: 18, rows: 8 });
    expect(gridFor('portrait', true)).toEqual({ cols: 8, rows: 18 });
  });
});

describe('collisions and bounds', () => {
  it('detects overlap but not touching edges', () => {
    expect(intersects({ x: 0, y: 0, w: 2, h: 2 }, { x: 1, y: 1, w: 2, h: 2 })).toBe(true);
    expect(intersects({ x: 0, y: 0, w: 2, h: 2 }, { x: 2, y: 0, w: 2, h: 2 })).toBe(false);
    expect(intersects({ x: 0, y: 0, w: 2, h: 2 }, { x: 0, y: 2, w: 2, h: 2 })).toBe(false);
  });
  it('checks bounds', () => {
    expect(inBounds({ x: 10, y: 4, w: 2, h: 2 }, L)).toBe(true);
    expect(inBounds({ x: 11, y: 4, w: 2, h: 2 }, L)).toBe(false);
    expect(inBounds({ x: 0, y: 0, w: 0, h: 1 }, L)).toBe(false);
    expect(inBounds({ x: -1, y: 0, w: 1, h: 1 }, L)).toBe(false);
  });
  it('clamps into the grid', () => {
    expect(clampRect({ x: 11, y: 5, w: 3, h: 3 }, L)).toEqual({ x: 9, y: 3, w: 3, h: 3 });
    expect(clampRect({ x: -2, y: -2, w: 20, h: 0 }, L)).toEqual({ x: 0, y: 0, w: 12, h: 1 });
  });
  it('reports conflicts', () => {
    const items = [
      { id: 'a', rect: { x: 0, y: 0, w: 3, h: 2 } },
      { id: 'b', rect: { x: 2, y: 1, w: 3, h: 2 } },
      { id: 'c', rect: { x: 6, y: 0, w: 1, h: 1 } },
      { id: 'd', rect: { x: 11, y: 5, w: 2, h: 1 } }
    ];
    expect(findConflicts(items, L).sort()).toEqual(['a', 'b', 'd']);
  });
});

describe('findFree', () => {
  it('finds the first free spot in reading order', () => {
    const taken = [{ x: 0, y: 0, w: 3, h: 2 }];
    expect(findFree({ w: 3, h: 2 }, taken, L)).toEqual({ x: 3, y: 0, w: 3, h: 2 });
  });
  it('returns null when nothing fits', () => {
    expect(findFree({ w: 2, h: 2 }, [{ x: 0, y: 0, w: 12, h: 6 }], L)).toBeNull();
    expect(findFree({ w: 13, h: 1 }, [], L)).toBeNull();
  });
  it('isFree combines bounds and overlap', () => {
    expect(isFree({ x: 0, y: 0, w: 2, h: 2 }, [{ x: 1, y: 1, w: 2, h: 2 }], L)).toBe(false);
    expect(isFree({ x: 4, y: 0, w: 2, h: 2 }, [{ x: 1, y: 1, w: 2, h: 2 }], L)).toBe(true);
  });
});

describe('place', () => {
  const base = [
    { id: 'a', rect: { x: 0, y: 0, w: 3, h: 2 } },
    { id: 'b', rect: { x: 3, y: 0, w: 3, h: 2 } }
  ];
  it('moves into free space without touching others', () => {
    const r = place(base, 'a', { x: 0, y: 3, w: 3, h: 2 }, L);
    expect(r?.find((i) => i.id === 'b')?.rect).toEqual({ x: 3, y: 0, w: 3, h: 2 });
  });
  it('pushes a hit widget down below the mover', () => {
    const r = place(base, 'a', { x: 2, y: 0, w: 3, h: 2 }, L);
    expect(r?.find((i) => i.id === 'b')?.rect).toEqual({ x: 3, y: 2, w: 3, h: 2 });
  });
  it('cascades pushes', () => {
    const items = [...base, { id: 'c', rect: { x: 3, y: 2, w: 3, h: 2 } }];
    const r = place(items, 'a', { x: 2, y: 0, w: 3, h: 2 }, L);
    expect(r?.find((i) => i.id === 'b')?.rect.y).toBe(2);
    expect(r?.find((i) => i.id === 'c')?.rect.y).toBe(4);
  });
  it('refuses a move that leaves the grid or runs out of rows', () => {
    expect(place(base, 'a', { x: 11, y: 0, w: 3, h: 2 }, L)).toBeNull();
    const tall = [{ id: 'a', rect: { x: 0, y: 0, w: 3, h: 2 } }, { id: 'b', rect: { x: 0, y: 4, w: 3, h: 2 } }];
    expect(place(tall, 'a', { x: 0, y: 3, w: 3, h: 2 }, L)).toBeNull();
  });
  it('does not change the input', () => {
    const copy = JSON.parse(JSON.stringify(base));
    place(base, 'a', { x: 2, y: 0, w: 3, h: 2 }, L);
    expect(base).toEqual(copy);
  });
});

describe('layoutFor', () => {
  const items: GridItem[] = [
    { id: 'clock', at: { x: 0, y: 0, w: 3, h: 2 } },
    { id: 'cpu', at: { x: 3, y: 0, w: 3, h: 2 } },
    { id: 'wide', at: { x: 0, y: 2, w: 12, h: 1 } },
    { id: 'land', at: { x: 6, y: 0, w: 2, h: 2 }, show: 'landscape' },
    { id: 'fixed', at: { x: 9, y: 0, w: 2, h: 2 }, portrait: { x: 4, y: 0, w: 2, h: 2 } }
  ];
  it('returns landscape positions as they are and hides portrait-only widgets', () => {
    const { placed } = layoutFor(items, 'landscape');
    expect(placed.map((p) => p.id)).toEqual(['clock', 'cpu', 'wide', 'land', 'fixed']);
  });
  it('auto-packs portrait in reading order around fixed positions', () => {
    const { placed, overflow } = layoutFor(items, 'portrait');
    const at = (id: string) => placed.find((p) => p.id === id)?.rect;
    expect(overflow).toEqual([]);
    expect(placed.find((p) => p.id === 'land')).toBeUndefined();
    expect(at('fixed')).toEqual({ x: 4, y: 0, w: 2, h: 2 });
    expect(at('clock')).toEqual({ x: 0, y: 0, w: 3, h: 2 });
    expect(at('cpu')).toEqual({ x: 0, y: 2, w: 3, h: 2 });
    expect(at('wide')).toEqual({ x: 0, y: 4, w: 6, h: 1 });
    expect(placed.find((p) => p.id === 'clock')?.auto).toBe(true);
    expect(placed.find((p) => p.id === 'fixed')?.auto).toBe(false);
  });
  it('never overlaps in portrait and reports overflow', () => {
    const many: GridItem[] = Array.from({ length: 8 }, (_, i) => ({ id: `w${i}`, at: { x: 0, y: i, w: 6, h: 2 } }));
    const { placed, overflow } = layoutFor(many, 'portrait');
    expect(findConflicts(placed, P)).toEqual([]);
    expect(placed.length).toBe(6);
    expect(overflow).toEqual(['w6', 'w7']);
  });
  it('honours show', () => {
    expect(visibleIn('portrait', 'landscape')).toBe(false);
    expect(visibleIn(undefined, 'portrait')).toBe(true);
    expect(visibleIn('both', 'portrait')).toBe(true);
  });
});

describe('fitGrid', () => {
  it('fits an undeclared layout to its bounding box with a floor', () => {
    expect(fitGrid([{ x: 0, y: 0, w: 2, h: 1 }])).toEqual({ cols: 6, rows: 3 });
    expect(fitGrid([{ x: 8, y: 0, w: 4, h: 5 }])).toEqual({ cols: 12, rows: 5 });
  });
});

describe('layoutForPanel (portrait fills the width and drops nothing)', () => {
  const item = (id: string, x: number, y: number, w: number, h: number): GridItem => ({ id, at: { x, y, w, h } });
  const demo = [item('a', 0, 0, 4, 2), item('b', 4, 0, 4, 3), item('c', 8, 0, 4, 2), item('d', 0, 2, 4, 3), item('e', 4, 3, 4, 3), item('f', 8, 2, 4, 2), item('g', 8, 4, 4, 2), item('h', 0, 5, 4, 1)];

  it('spans the full width for widgets a third of the landscape width or wider', () => {
    const { placed } = layoutForPanel(demo, 'portrait', P, 12);
    for (const p of placed) expect(p.rect.x + p.rect.w).toBe(P.cols);
    expect(placed.every((p) => p.rect.x === 0 && p.rect.w === P.cols)).toBe(true);
  });
  it('places every widget even when the stack is taller than the grid', () => {
    const r = layoutForPanel(demo, 'portrait', P, 12);
    expect(r.overflow).toEqual([]);
    expect(r.placed).toHaveLength(demo.length);
    expect(r.rows).toBeGreaterThan(P.rows);
    expect(findConflicts(r.placed.map((p) => ({ id: p.id, rect: p.rect })), { cols: P.cols, rows: r.rows })).toEqual([]);
  });
  it('lets narrow widgets share a row at half width', () => {
    const r = layoutForPanel([item('s1', 0, 0, 2, 2), item('s2', 2, 0, 2, 2)], 'portrait', P, 12);
    expect(r.placed.map((p) => p.rect)).toEqual([{ x: 0, y: 0, w: 3, h: 2 }, { x: 3, y: 0, w: 3, h: 2 }]);
    expect(portraitSpan({ x: 0, y: 0, w: 4, h: 1 }, 12, 6)).toBe(6);
  });
  it('keeps explicit portrait rects and packs the rest around them', () => {
    const r = layoutForPanel([{ ...item('fixed', 0, 0, 4, 2), portrait: { x: 0, y: 0, w: 6, h: 3 } }, item('loose', 4, 0, 4, 2)], 'portrait', P, 12);
    expect(r.placed.find((p) => p.id === 'fixed')?.rect).toEqual({ x: 0, y: 0, w: 6, h: 3 });
    expect(r.placed.find((p) => p.id === 'loose')?.rect).toEqual({ x: 0, y: 3, w: 6, h: 2 });
  });
  it('leaves landscape as declared', () => {
    const r = layoutForPanel(demo, 'landscape', L);
    expect(r.placed.map((p) => p.rect)).toEqual(demo.map((d) => d.at));
    expect(r.rows).toBe(L.rows);
  });
});