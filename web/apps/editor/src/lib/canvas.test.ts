import { describe, expect, it } from 'vitest';
import { cellAt, cellDelta, moveBy, resizeBy, resolveGesture, swap, widgetAt, type Item } from './canvas';

const grid = { cols: 12, rows: 6 };
const items = (): Item[] => [
  { id: 'a', rect: { x: 0, y: 0, w: 4, h: 2 } },
  { id: 'b', rect: { x: 4, y: 0, w: 4, h: 2 } },
  { id: 'c', rect: { x: 0, y: 2, w: 2, h: 2 } }
];
const rectOf = (list: Item[] | null, id: string) => list?.find((i) => i.id === id)?.rect;

describe('keyboard moves', () => {
  it('moves by one cell and refuses to leave the grid', () => {
    expect(rectOf(moveBy(items(), 'c', 1, 0, grid), 'c')).toEqual({ x: 1, y: 2, w: 2, h: 2 });
    expect(moveBy(items(), 'a', -1, 0, grid)).toBeNull();
    expect(moveBy(items(), 'c', 0, 5, grid)).toBeNull();
  });

  it('pushes a widget that is in the way down instead of overlapping it', () => {
    const out = moveBy(items(), 'a', 1, 0, grid);
    expect(rectOf(out, 'a')).toEqual({ x: 1, y: 0, w: 4, h: 2 });
    expect(rectOf(out, 'b')).toEqual({ x: 4, y: 2, w: 4, h: 2 });
  });

  it('refuses a push that runs out of rows', () => {
    const full: Item[] = [
      { id: 'top', rect: { x: 0, y: 0, w: 2, h: 3 } },
      { id: 'bottom', rect: { x: 0, y: 3, w: 2, h: 3 } }
    ];
    expect(moveBy(full, 'top', 0, 1, grid)).toBeNull();
  });

  it('ignores a zero move and an unknown id', () => {
    expect(moveBy(items(), 'a', 0, 0, grid)).toBeNull();
    expect(moveBy(items(), 'nope', 1, 0, grid)).toBeNull();
  });
});

describe('resize', () => {
  it('resizes from the left and top edges and keeps the opposite edge fixed', () => {
    const limits = { min: [1, 1] as [number, number], max: [6, 4] as [number, number] };
    // Left edge dragged one cell right: x moves, width shrinks, the right edge stays at 2.
    expect(rectOf(resizeBy(items(), 'c', -1, 0, grid, limits, 1, 0), 'c')).toEqual({ x: 1, y: 2, w: 1, h: 2 });
    // Top edge dragged one cell down: y moves, height shrinks, the bottom edge stays at 4.
    expect(rectOf(resizeBy(items(), 'c', 0, -1, grid, limits, 0, 1), 'c')).toEqual({ x: 0, y: 3, w: 2, h: 1 });
    // Left edge dragged past the grid edge is refused.
    expect(resizeBy(items(), 'c', 1, 0, grid, limits, -1, 0)).toBeNull();
    // Through resolveGesture, as the canvas does it.
    const out = resolveGesture(items(), { kind: 'resize', id: 'c', dw: -1, dh: 0, dx: 1, dy: 0 }, grid, limits);
    expect(rectOf(out?.items ?? null, 'c')).toEqual({ x: 1, y: 2, w: 1, h: 2 });
  });
  it('grows and shrinks by cells inside the manifest limits', () => {
    const limits = { min: [2, 1] as [number, number], max: [6, 3] as [number, number] };
    expect(rectOf(resizeBy(items(), 'c', 1, 0, grid, limits), 'c')).toEqual({ x: 0, y: 2, w: 3, h: 2 });
    expect(resizeBy(items(), 'c', -1, 0, grid, limits)).toBeNull();
    expect(resizeBy(items(), 'a', 3, 0, grid, limits)).toBeNull();
    expect(resizeBy(items(), 'a', 0, 2, grid, limits)).toBeNull();
  });

  it('pushes widgets below when growing into them', () => {
    expect(rectOf(resizeBy(items(), 'a', 0, 1, grid), 'c')).toEqual({ x: 0, y: 3, w: 2, h: 2 });
  });
});

describe('swap', () => {
  it('exchanges top left corners and keeps sizes', () => {
    const out = swap(items(), 'a', 'c', grid);
    expect(rectOf(out, 'a')).toEqual({ x: 0, y: 2, w: 4, h: 2 });
    expect(rectOf(out, 'c')).toEqual({ x: 0, y: 0, w: 2, h: 2 });
  });

  it('refuses when a swapped widget would collide or leave the grid', () => {
    expect(swap(items(), 'a', 'b', grid)).not.toBeNull();
    const wide: Item[] = [
      { id: 'w', rect: { x: 0, y: 0, w: 12, h: 1 } },
      { id: 's', rect: { x: 0, y: 1, w: 2, h: 1 } },
      { id: 'o', rect: { x: 2, y: 1, w: 1, h: 1 } }
    ];
    expect(swap(wide, 'w', 'o', grid)).toBeNull();
    expect(swap(items(), 'a', 'a', grid)).toBeNull();
  });
});

describe('gestures', () => {
  it('dropping with the pointer over another widget swaps them', () => {
    const out = resolveGesture(items(), { kind: 'move', id: 'c', dx: 5, dy: -2, pointer: { x: 5, y: 1 } }, grid);
    expect(out?.swappedWith).toBe('b');
    expect(rectOf(out?.items ?? null, 'c')).toEqual({ x: 4, y: 0, w: 2, h: 2 });
  });

  it('falls back to a push when the swap does not fit, and to a refusal when that does not fit either', () => {
    expect(resolveGesture(items(), { kind: 'move', id: 'c', dx: 20, dy: 0, pointer: { x: 11, y: 2 } }, grid)).toBeNull();
    const out = resolveGesture(items(), { kind: 'move', id: 'c', dx: 3, dy: 0, pointer: { x: 3, y: 2 } }, grid);
    expect(out?.swappedWith).toBeUndefined();
    expect(rectOf(out?.items ?? null, 'c')).toEqual({ x: 3, y: 2, w: 2, h: 2 });
  });

  it('resizes through the same path', () => {
    const out = resolveGesture(items(), { kind: 'resize', id: 'c', dw: 2, dh: 0 }, grid);
    expect(rectOf(out?.items ?? null, 'c')?.w).toBe(4);
  });
});

describe('pointer math', () => {
  it('turns pixels into whole cells and finds the cell and widget under a point', () => {
    expect(cellDelta(130, -45, 100, 100)).toEqual({ dx: 1, dy: -0 });
    expect(cellDelta(160, 160, 100, 100)).toEqual({ dx: 2, dy: 2 });
    expect(cellDelta(10, 10, 0, 0)).toEqual({ dx: 0, dy: 0 });
    expect(cellAt(599, 299, 1200, 600, grid)).toEqual({ x: 5, y: 2 });
    expect(cellAt(5000, -5, 1200, 600, grid)).toEqual({ x: 11, y: 0 });
    expect(widgetAt(items(), { x: 5, y: 1 })?.id).toBe('b');
    expect(widgetAt(items(), { x: 5, y: 1 }, 'b')).toBeUndefined();
  });
});
