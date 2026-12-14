// Grid math. Pure functions, no DOM. Coordinates are zero-based cells; x grows right, y grows down.
// BLUEPRINT.md section 13.4: landscape 12 x 6, portrait 6 x 12, tablets 18 x 8 and 8 x 18.

export type Orientation = 'landscape' | 'portrait';
export type Show = 'both' | Orientation;

export interface GridSize { cols: number; rows: number }
export interface Rect { x: number; y: number; w: number; h: number }

export interface GridItem {
  id: string;
  /** Landscape position. */
  at: Rect;
  /** Optional portrait position. Missing means auto-pack. */
  portrait?: Rect;
  show?: Show;
}

export function gridFor(orientation: Orientation, tablet = false): GridSize {
  const [long, short] = tablet ? [18, 8] : [12, 6];
  return orientation === 'landscape' ? { cols: long, rows: short } : { cols: short, rows: long };
}

export function intersects(a: Rect, b: Rect): boolean {
  return a.x < b.x + b.w && b.x < a.x + a.w && a.y < b.y + b.h && b.y < a.y + a.h;
}

export function inBounds(r: Rect, g: GridSize): boolean {
  return r.w >= 1 && r.h >= 1 && r.x >= 0 && r.y >= 0 && r.x + r.w <= g.cols && r.y + r.h <= g.rows;
}

/** Forces a rect to be at least 1 x 1 and inside the grid. Size is kept when it fits, shrunk when it cannot. */
export function clampRect(r: Rect, g: GridSize): Rect {
  const w = Math.min(Math.max(1, Math.round(r.w)), g.cols);
  const h = Math.min(Math.max(1, Math.round(r.h)), g.rows);
  return {
    w,
    h,
    x: Math.min(Math.max(0, Math.round(r.x)), g.cols - w),
    y: Math.min(Math.max(0, Math.round(r.y)), g.rows - h)
  };
}

export function isFree(r: Rect, taken: readonly Rect[], g: GridSize): boolean {
  return inBounds(r, g) && !taken.some((t) => intersects(r, t));
}

/** First free position in reading order (rows top to bottom, then left to right), or null when nothing fits. */
export function findFree(size: { w: number; h: number }, taken: readonly Rect[], g: GridSize): Rect | null {
  for (let y = 0; y + size.h <= g.rows; y++) {
    for (let x = 0; x + size.w <= g.cols; x++) {
      const r = { x, y, w: size.w, h: size.h };
      if (!taken.some((t) => intersects(r, t))) return r;
    }
  }
  return null;
}

/** Ids of items whose rect overlaps another item's rect or leaves the grid. */
export function findConflicts(items: ReadonlyArray<{ id: string; rect: Rect }>, g: GridSize): string[] {
  const bad = new Set<string>();
  items.forEach((a, i) => {
    if (!inBounds(a.rect, g)) bad.add(a.id);
    for (let j = i + 1; j < items.length; j++) {
      const b = items[j] as { id: string; rect: Rect };
      if (intersects(a.rect, b.rect)) {
        bad.add(a.id);
        bad.add(b.id);
      }
    }
  });
  return [...bad];
}

/**
 * Moves or resizes one item. Items it lands on are pushed down just far enough, and so on for items they hit in turn.
 * Returns null when the move leaves the grid or the push would run out of rows. The editor shows that as a refused drop.
 */
export function place(
  items: ReadonlyArray<{ id: string; rect: Rect }>,
  id: string,
  next: Rect,
  g: GridSize
): Array<{ id: string; rect: Rect }> | null {
  if (!inBounds(next, g)) return null;
  const out = items.map((i) => ({ id: i.id, rect: i.id === id ? next : { ...i.rect } }));
  const queue = [id];
  let guard = 0;
  while (queue.length > 0) {
    if (guard++ > items.length * items.length + 10) return null;
    const nextId = queue.shift();
    const pusher = out.find((o) => o.id === nextId) as { id: string; rect: Rect };
    for (const other of out) {
      if (other.id === pusher.id || !intersects(pusher.rect, other.rect)) continue;
      other.rect = { ...other.rect, y: pusher.rect.y + pusher.rect.h };
      if (other.rect.y + other.rect.h > g.rows) return null;
      queue.push(other.id);
    }
  }
  return out;
}

/** Portrait size for a widget that only has a landscape rect: same cell counts, clamped to the portrait grid. */
export function portraitSize(at: Rect, g: GridSize): { w: number; h: number } {
  return { w: Math.min(at.w, g.cols), h: Math.min(at.h, g.rows) };
}

export function visibleIn(show: Show | undefined, orientation: Orientation): boolean {
  return show === undefined || show === 'both' || show === orientation;
}

export interface Placed { id: string; rect: Rect; auto: boolean }

/**
 * Positions for one orientation. Landscape uses `at`. Portrait uses `portrait` when given and packs the rest in
 * reading order of their landscape position, around the fixed ones. Items hidden in this orientation are left out.
 * An item that does not fit anywhere is returned in `overflow` so the editor can warn.
 */
export function layoutFor(
  items: readonly GridItem[],
  orientation: Orientation,
  g: GridSize = gridFor(orientation)
): { placed: Placed[]; overflow: string[] } {
  const shown = items.filter((i) => visibleIn(i.show, orientation));
  if (orientation === 'landscape') {
    return { placed: shown.map((i) => ({ id: i.id, rect: i.at, auto: false })), overflow: [] };
  }
  const placed: Placed[] = [];
  for (const i of shown) if (i.portrait) placed.push({ id: i.id, rect: i.portrait, auto: false });
  const overflow: string[] = [];
  const loose = shown
    .filter((i) => !i.portrait)
    .sort((a, b) => a.at.y - b.at.y || a.at.x - b.at.x);
  for (const i of loose) {
    const spot = findFree(portraitSize(i.at, g), placed.map((p) => p.rect), g);
    if (spot) placed.push({ id: i.id, rect: spot, auto: true });
    else overflow.push(i.id);
  }
  return { placed, overflow };
}

/**
 * Grid for a layout that does not declare one (early agent layouts): the bounding box of its widgets,
 * with at least 6 columns and 3 rows so a lone widget does not fill the screen.
 */
export function fitGrid(rects: readonly Rect[]): GridSize {
  let cols = 6;
  let rows = 3;
  for (const r of rects) {
    cols = Math.max(cols, r.x + r.w);
    rows = Math.max(rows, r.y + r.h);
  }
  return { cols, rows };
}


/**
 * Portrait width for a widget that only has a landscape rect. A phone column is narrow, so a widget that took a
 * third or more of the landscape width spans the whole portrait width; a narrower one takes half, so two small
 * widgets still sit side by side. Keeps the grid edge to edge instead of leaving a dead column.
 */
export function portraitSpan(at: Rect, landscapeCols: number, cols: number): number {
  return at.w * 3 >= landscapeCols ? cols : Math.max(1, Math.ceil(cols / 2));
}

/**
 * Panel placement. Same as `layoutFor` for landscape. In portrait, auto-packed widgets span the full width (see
 * `portraitSpan`) and stack downward without a row limit, so no widget is dropped; the page scrolls when the rows
 * need more room than the screen has. `rows` is the row count the page needs (at least the grid's).
 * `overflow` only holds widgets that cannot exist at all (a fixed portrait rect that collides).
 */
export function layoutForPanel(
  items: readonly GridItem[],
  orientation: Orientation,
  g: GridSize,
  landscapeCols: number = orientation === 'portrait' ? g.rows : g.cols
): { placed: Placed[]; overflow: string[]; rows: number } {
  const shown = items.filter((i) => visibleIn(i.show, orientation));
  if (orientation === 'landscape') {
    const placed = shown.map((i) => ({ id: i.id, rect: i.at, auto: false }));
    return { placed, overflow: [], rows: Math.max(g.rows, ...placed.map((p) => p.rect.y + p.rect.h)) };
  }
  const placed: Placed[] = [];
  for (const i of shown) if (i.portrait) placed.push({ id: i.id, rect: clampRect(i.portrait, { cols: g.cols, rows: Number.MAX_SAFE_INTEGER }), auto: false });
  const loose = shown.filter((i) => !i.portrait).sort((a, b) => a.at.y - b.at.y || a.at.x - b.at.x);
  const tall = { cols: g.cols, rows: 10_000 };
  for (const i of loose) {
    const size = { w: portraitSpan(i.at, landscapeCols, g.cols), h: Math.max(1, Math.round(i.at.h)) };
    const spot = findFree(size, placed.map((p) => p.rect), tall);
    if (spot) placed.push({ id: i.id, rect: spot, auto: true });
  }
  const placedIds = new Set(placed.map((p) => p.id));
  const overflow = shown.filter((i) => !placedIds.has(i.id)).map((i) => i.id);
  return { placed, overflow, rows: Math.max(g.rows, ...placed.map((p) => p.rect.y + p.rect.h)) };
}
