// Canvas operations: keyboard moves, resizes, swaps and pointer to cell math. Pure; built on @rustydeck/grid.
import { inBounds, intersects, place, type GridSize, type Rect } from '@rustydeck/grid';
import type { EWidget } from './layout';

export type Item = { id: string; rect: Rect };
export type Limits = { min: [number, number]; max: [number, number] };

export function itemsOf(widgets: readonly EWidget[]): Item[] {
  return widgets.map((w) => ({ id: w.id, rect: w.at }));
}

export const FULL_LIMITS: Limits = { min: [1, 1], max: [Infinity, Infinity] };

/** Moves one widget by whole cells. Widgets in the way are pushed down. Null when the move is refused. */
export function moveBy(items: readonly Item[], id: string, dx: number, dy: number, grid: GridSize): Item[] | null {
  const cur = items.find((i) => i.id === id);
  if (!cur || (dx === 0 && dy === 0)) return null;
  return place(items, id, { ...cur.rect, x: cur.rect.x + dx, y: cur.rect.y + dy }, grid);
}

/**
 * Grows or shrinks one widget by whole cells, within the manifest's size limits. dx and dy move the top left corner
 * (dragging the left or top edge); dw and dh change the size. Null when refused.
 */
export function resizeBy(
  items: readonly Item[],
  id: string,
  dw: number,
  dh: number,
  grid: GridSize,
  limits: Limits = FULL_LIMITS,
  dx = 0,
  dy = 0
): Item[] | null {
  const cur = items.find((i) => i.id === id);
  if (!cur || (dw === 0 && dh === 0 && dx === 0 && dy === 0)) return null;
  const w = cur.rect.w + dw;
  const h = cur.rect.h + dh;
  if (w < limits.min[0] || h < limits.min[1] || w > limits.max[0] || h > limits.max[1]) return null;
  return place(items, id, { x: cur.rect.x + dx, y: cur.rect.y + dy, w, h }, grid);
}

/**
 * Swaps the positions of two widgets. Each keeps its own size and takes the other's top left corner.
 * Null when that would leave the grid or overlap a third widget.
 */
export function swap(items: readonly Item[], aId: string, bId: string, grid: GridSize): Item[] | null {
  const a = items.find((i) => i.id === aId);
  const b = items.find((i) => i.id === bId);
  if (!a || !b || a.id === b.id) return null;
  const na: Rect = { ...a.rect, x: b.rect.x, y: b.rect.y };
  const nb: Rect = { ...b.rect, x: a.rect.x, y: a.rect.y };
  if (!inBounds(na, grid) || !inBounds(nb, grid) || intersects(na, nb)) return null;
  const out = items.map((i) => (i.id === aId ? { id: i.id, rect: na } : i.id === bId ? { id: i.id, rect: nb } : i));
  const others = out.filter((i) => i.id !== aId && i.id !== bId);
  if (others.some((o) => intersects(o.rect, na) || intersects(o.rect, nb))) return null;
  return out;
}

/** The widget whose rect holds this cell, ignoring `except`. */
export function widgetAt(items: readonly Item[], cell: { x: number; y: number }, except?: string): Item | undefined {
  return items.find(
    (i) => i.id !== except && cell.x >= i.rect.x && cell.x < i.rect.x + i.rect.w && cell.y >= i.rect.y && cell.y < i.rect.y + i.rect.h
  );
}

/** Pointer offset in pixels to a whole-cell offset. */
export function cellDelta(dxPx: number, dyPx: number, cellW: number, cellH: number): { dx: number; dy: number } {
  if (cellW <= 0 || cellH <= 0) return { dx: 0, dy: 0 };
  return { dx: Math.round(dxPx / cellW), dy: Math.round(dyPx / cellH) };
}

/** The cell under a pointer position inside the canvas box. */
export function cellAt(xPx: number, yPx: number, width: number, height: number, grid: GridSize): { x: number; y: number } {
  const x = Math.floor((xPx / Math.max(width, 1)) * grid.cols);
  const y = Math.floor((yPx / Math.max(height, 1)) * grid.rows);
  return { x: Math.min(Math.max(0, x), grid.cols - 1), y: Math.min(Math.max(0, y), grid.rows - 1) };
}

export type Gesture =
  | { kind: 'move'; id: string; dx: number; dy: number; pointer: { x: number; y: number } }
  | { kind: 'resize'; id: string; dw: number; dh: number; dx?: number; dy?: number };

export interface Outcome {
  items: Item[];
  /** Set when the drop swapped two widgets. */
  swappedWith?: string;
}

/**
 * What a finished or in-progress drag would do. Dropping with the pointer over another widget swaps them when that
 * fits; otherwise the move pushes widgets down like the keyboard does. Null means the drop is refused.
 */
export function resolveGesture(items: readonly Item[], g: Gesture, grid: GridSize, limits: Limits = FULL_LIMITS): Outcome | null {
  if (g.kind === 'resize') {
    const next = resizeBy(items, g.id, g.dw, g.dh, grid, limits, g.dx ?? 0, g.dy ?? 0);
    return next ? { items: next } : null;
  }
  const cur = items.find((i) => i.id === g.id);
  if (!cur) return null;
  const target = widgetAt(items, g.pointer, g.id);
  if (target && (g.dx !== 0 || g.dy !== 0)) {
    const swapped = swap(items, g.id, target.id, grid);
    if (swapped) return { items: swapped, swappedWith: target.id };
  }
  const moved = moveBy(items, g.id, g.dx, g.dy, grid);
  return moved ? { items: moved } : null;
}
