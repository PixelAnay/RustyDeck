// Turns the agent's `layout` topic into typed pages. Tolerant on purpose: a bad widget is skipped, not fatal.
import { fitGrid, gridFor, layoutForPanel, type GridItem, type GridSize, type Orientation, type Placed, type Rect, type Show } from '@rustydeck/grid';

export interface WidgetCfg {
  id: string;
  type: string;
  at: Rect;
  portrait?: Rect;
  show: Show;
  /** Everything that is not placement: `options` plus early flat fields such as `topic` and `label`. */
  options: Record<string, unknown>;
}

export interface PageCfg {
  id: string;
  title: string;
  widgets: WidgetCfg[];
  /** Seconds of inactivity before the panel returns home from this page. 0 turns it off. */
  idleReturnSec?: number;
}

export interface LayoutCfg {
  pages: PageCfg[];
  /** Landscape grid. Portrait is the same grid turned. */
  grid: GridSize;
  homeIndex: number;
  idleReturnSec: number;
}

const PLACEMENT_KEYS = new Set(['id', 'type', 'at', 'portrait', 'show', 'options', 'x', 'y', 'w', 'h']);
const DEFAULT_IDLE_SEC = 60;

function isRecord(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

function toRect(v: unknown): Rect | null {
  let r: unknown[] | null = null;
  if (Array.isArray(v) && v.length === 4) r = v;
  else if (isRecord(v)) r = [v.x, v.y, v.w, v.h];
  if (!r || !r.every((n) => typeof n === 'number' && Number.isFinite(n))) return null;
  const [x, y, w, h] = r as number[];
  if ((w as number) < 1 || (h as number) < 1 || (x as number) < 0 || (y as number) < 0) return null;
  return { x: x as number, y: y as number, w: w as number, h: h as number };
}

export function normalizeWidget(raw: unknown, fallbackId: string): WidgetCfg | null {
  if (!isRecord(raw) || typeof raw.type !== 'string' || raw.type === '') return null;
  const at = toRect(raw.at) ?? toRect(raw);
  if (!at) return null;
  const options: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(raw)) if (!PLACEMENT_KEYS.has(k)) options[k] = v;
  if (isRecord(raw.options)) Object.assign(options, raw.options);
  const show = raw.show === 'landscape' || raw.show === 'portrait' ? raw.show : 'both';
  const portrait = toRect(raw.portrait) ?? undefined;
  return { id: typeof raw.id === 'string' && raw.id !== '' ? raw.id : fallbackId, type: raw.type, at, ...(portrait ? { portrait } : {}), show, options };
}

export interface NormalizeOptions {
  /** Keep pages marked hidden: true. The editor preview shows the page being edited even when it is hidden. */
  keepHidden?: boolean;
}

export function normalizeLayout(raw: unknown, opts: NormalizeOptions = {}): LayoutCfg | null {
  if (!isRecord(raw) || !Array.isArray(raw.pages)) return null;
  const pages: PageCfg[] = [];
  let home = -1;
  raw.pages.forEach((p, pi) => {
    if (!isRecord(p)) return;
    if (p.hidden === true && !opts.keepHidden) return;
    const id = typeof p.id === 'string' && p.id !== '' ? p.id : `page-${pi + 1}`;
    const seen = new Set<string>();
    const widgets: WidgetCfg[] = [];
    (Array.isArray(p.widgets) ? p.widgets : []).forEach((w, wi) => {
      const cfg = normalizeWidget(w, `${id}-${wi + 1}`);
      if (!cfg || seen.has(cfg.id)) return;
      seen.add(cfg.id);
      widgets.push(cfg);
    });
    if (p.home === true && home < 0) home = pages.length;
    pages.push({
      id,
      title: typeof p.title === 'string' && p.title !== '' ? p.title : id,
      widgets,
      ...(typeof p.idleReturnSec === 'number' && p.idleReturnSec >= 0 ? { idleReturnSec: p.idleReturnSec } : {})
    });
  });
  const declared = isRecord(raw.grid) && typeof raw.grid.cols === 'number' && typeof raw.grid.rows === 'number' && raw.grid.cols >= 1 && raw.grid.rows >= 1 ? { cols: raw.grid.cols, rows: raw.grid.rows } : null;
  const all = pages.flatMap((p) => p.widgets.map((w) => w.at));
  const grid = declared ?? (all.length > 0 ? fitGrid(all) : gridFor('landscape'));
  return {
    pages,
    grid,
    homeIndex: home >= 0 ? home : 0,
    idleReturnSec: typeof raw.idleReturnSec === 'number' && raw.idleReturnSec >= 0 ? raw.idleReturnSec : DEFAULT_IDLE_SEC
  };
}

export function gridForOrientation(layout: LayoutCfg, orientation: Orientation): GridSize {
  return orientation === 'landscape' ? layout.grid : { cols: layout.grid.rows, rows: layout.grid.cols };
}

export function orientationOf(width: number, height: number): Orientation {
  return width >= height ? 'landscape' : 'portrait';
}

/** Placed widgets of one page for the current orientation, with portrait auto-pack. */
export function placePage(page: PageCfg, layout: LayoutCfg, orientation: Orientation): { placed: Array<Placed & { cfg: WidgetCfg }>; overflow: string[]; rows: number } {
  const items: GridItem[] = page.widgets.map((w) => ({ id: w.id, at: w.at, ...(w.portrait ? { portrait: w.portrait } : {}), show: w.show }));
  const grid = gridForOrientation(layout, orientation);
  const { placed, overflow, rows } = layoutForPanel(items, orientation, grid, layout.grid.cols);
  const byId = new Map(page.widgets.map((w) => [w.id, w]));
  return { placed: placed.map((p) => ({ ...p, cfg: byId.get(p.id) as WidgetCfg })), overflow, rows };
}

/** Index of the page with this id, or `fallback` (clamped) when it no longer exists. Keeps the user on their page when the layout changes. */
export function indexOfPage(layout: LayoutCfg, id: string | null, fallback: number): number {
  const i = id === null ? -1 : layout.pages.findIndex((p) => p.id === id);
  if (i >= 0) return i;
  return Math.min(Math.max(0, fallback), Math.max(0, layout.pages.length - 1));
}