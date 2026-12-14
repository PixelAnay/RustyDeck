// The editor's model of `layouts/<profile>` and the pure operations on it (BLUEPRINT.md 13.4, 14.2).
// Every operation returns a new document, so the undo stack can hold plain snapshots.
import { clampRect, findFree, fitGrid, gridFor, type GridSize, type Rect, type Show } from '@rustydeck/grid';

export type Options = Record<string, unknown>;

export interface EWidget {
  id: string;
  type: string;
  at: Rect;
  portrait?: Rect;
  show: Show;
  options: Options;
}

export interface EPage {
  id: string;
  title: string;
  hidden: boolean;
  widgets: EWidget[];
  /** Keys the editor does not own (for example `idleReturnSec`), written back untouched. */
  extra: Record<string, unknown>;
}

export interface EDoc {
  grid: GridSize;
  pages: EPage[];
  /** Root keys the editor does not own (`schema`, `home`, ...), written back untouched. */
  extra: Record<string, unknown>;
}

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

const PLACEMENT_KEYS = new Set(['id', 'type', 'at', 'portrait', 'show', 'options', 'x', 'y', 'w', 'h']);
const PAGE_OWN_KEYS = new Set(['id', 'title', 'hidden', 'widgets']);
const ROOT_OWN_KEYS = new Set(['grid', 'pages']);
const FALLBACK_SIZE = { w: 2, h: 2 };

/** Wide enough for the legacy layouts the first agent wrote, which counted 6 columns by 3 rows. */
const LEGACY_MAX = { cols: 6, rows: 3 };

function scaleRect(r: Rect, k: number): Rect {
  return { x: r.x * k, y: r.y * k, w: r.w * k, h: r.h * k };
}

/**
 * Reads the agent's JSON into an editable document. Tolerant like the panel: flat legacy fields become options.
 * A layout without a declared grid that fits the old 6 x 3 area is doubled onto the 12 x 6 grid, so it looks the same.
 */
export function parseLayout(raw: unknown): EDoc {
  const root = isRecord(raw) ? raw : {};
  const rawPages = Array.isArray(root.pages) ? root.pages : [];

  const declared =
    isRecord(root.grid) && typeof root.grid.cols === 'number' && typeof root.grid.rows === 'number' && root.grid.cols >= 1 && root.grid.rows >= 1
      ? { cols: Math.floor(root.grid.cols), rows: Math.floor(root.grid.rows) }
      : null;

  const rects: Rect[] = [];
  for (const p of rawPages) {
    if (!isRecord(p) || !Array.isArray(p.widgets)) continue;
    for (const w of p.widgets) {
      const r = isRecord(w) ? (toRect(w.at) ?? toRect(w)) : null;
      if (r) rects.push(r);
    }
  }
  let grid: GridSize;
  let scale = 1;
  if (declared) grid = declared;
  else {
    const fit = fitGrid(rects);
    if (fit.cols <= LEGACY_MAX.cols && fit.rows <= LEGACY_MAX.rows) {
      grid = gridFor('landscape');
      scale = 2;
    } else grid = { cols: Math.max(12, fit.cols), rows: Math.max(6, fit.rows) };
  }

  const usedPageIds = new Set<string>();
  const pages: EPage[] = rawPages.filter(isRecord).map((p, pi) => {
    let id = typeof p.id === 'string' && p.id !== '' ? p.id : `page-${pi + 1}`;
    while (usedPageIds.has(id)) id = `${id}-2`;
    usedPageIds.add(id);
    const usedIds = new Set<string>();
    const widgets: EWidget[] = [];
    (Array.isArray(p.widgets) ? p.widgets : []).forEach((w, wi) => {
      if (!isRecord(w) || typeof w.type !== 'string' || w.type === '') return;
      const at = scaleRect(toRect(w.at) ?? toRect(w) ?? { x: 0, y: 0, ...FALLBACK_SIZE }, scale);
      const options: Options = {};
      for (const [k, v] of Object.entries(w)) if (!PLACEMENT_KEYS.has(k)) options[k] = v;
      if (isRecord(w.options)) Object.assign(options, w.options);
      const portrait = toRect(w.portrait);
      let wid = typeof w.id === 'string' && w.id !== '' ? w.id : `${w.type}-${wi + 1}`;
      while (usedIds.has(wid)) wid = `${wid}-2`;
      usedIds.add(wid);
      widgets.push({
        id: wid,
        type: w.type,
        at,
        ...(portrait ? { portrait } : {}),
        show: w.show === 'landscape' || w.show === 'portrait' ? w.show : 'both',
        options
      });
    });
    const extra: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(p)) if (!PAGE_OWN_KEYS.has(k)) extra[k] = v;
    return { id, title: typeof p.title === 'string' && p.title !== '' ? p.title : id, hidden: p.hidden === true, widgets, extra };
  });

  const extra: Record<string, unknown> = {};
  for (const [k, v] of Object.entries(root)) if (!ROOT_OWN_KEYS.has(k)) extra[k] = v;
  return { grid, pages, extra };
}

/** Options without null or undefined values: the agent stores layouts as TOML, which has no null. */
export function cleanOptions(options: Options): Options {
  const out: Options = {};
  for (const [k, v] of Object.entries(options)) if (v !== null && v !== undefined) out[k] = v;
  return out;
}

/** The JSON the agent and the preview receive. Also the shape the panel's layout store reads. */
export function serializeLayout(doc: EDoc): Record<string, unknown> {
  return {
    schema: 1,
    ...doc.extra,
    grid: { cols: doc.grid.cols, rows: doc.grid.rows },
    pages: doc.pages.map((p) => ({
      ...p.extra,
      id: p.id,
      title: p.title,
      ...(p.hidden ? { hidden: true } : {}),
      widgets: p.widgets.map((w) => {
        const options = cleanOptions(w.options);
        return {
          id: w.id,
          type: w.type,
          at: { ...w.at },
          ...(w.portrait ? { portrait: { ...w.portrait } } : {}),
          ...(w.show !== 'both' ? { show: w.show } : {}),
          ...(Object.keys(options).length > 0 ? { options } : {})
        };
      })
    }))
  };
}

export function docsEqual(a: EDoc, b: EDoc): boolean {
  return JSON.stringify(serializeLayout(a)) === JSON.stringify(serializeLayout(b));
}

export function findPage(doc: EDoc, id: string | null): EPage | undefined {
  return id === null ? undefined : doc.pages.find((p) => p.id === id);
}

function mapPage(doc: EDoc, pageId: string, fn: (p: EPage) => EPage): EDoc {
  return { ...doc, pages: doc.pages.map((p) => (p.id === pageId ? fn(p) : p)) };
}

function slug(text: string): string {
  const s = text
    .toLowerCase()
    .normalize('NFKD')
    .replace(/[\u0300-\u036f]/g, '')
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^-+|-+$/g, '');
  return s === '' ? 'page' : s.slice(0, 32);
}

export function uniqueId(base: string, taken: Iterable<string>): string {
  const used = new Set(taken);
  if (!used.has(base)) return base;
  let n = 2;
  while (used.has(`${base}-${n}`)) n++;
  return `${base}-${n}`;
}

export interface WidgetSeed {
  type: string;
  at: Rect;
  options?: Options;
}

export function addPage(doc: EDoc, title: string, seeds: readonly WidgetSeed[] = []): { doc: EDoc; pageId: string } {
  const pageId = uniqueId(slug(title), doc.pages.map((p) => p.id));
  const widgets: EWidget[] = [];
  for (const s of seeds) {
    widgets.push({
      id: uniqueId(s.type, widgets.map((w) => w.id)),
      type: s.type,
      at: { ...s.at },
      show: 'both',
      options: { ...(s.options ?? {}) }
    });
  }
  const page: EPage = { id: pageId, title, hidden: false, widgets, extra: {} };
  return { doc: { ...doc, pages: [...doc.pages, page] }, pageId };
}

export function renamePage(doc: EDoc, pageId: string, title: string): EDoc {
  const clean = title.trim();
  if (clean === '') return doc;
  return mapPage(doc, pageId, (p) => ({ ...p, title: clean }));
}

export function setPageHidden(doc: EDoc, pageId: string, hidden: boolean): EDoc {
  return mapPage(doc, pageId, (p) => ({ ...p, hidden }));
}

/** Moves a page to `toIndex` (clamped). Returns the same document when nothing changes. */
export function movePage(doc: EDoc, pageId: string, toIndex: number): EDoc {
  const from = doc.pages.findIndex((p) => p.id === pageId);
  if (from < 0) return doc;
  const to = Math.min(Math.max(0, toIndex), doc.pages.length - 1);
  if (to === from) return doc;
  const pages = [...doc.pages];
  const [moved] = pages.splice(from, 1);
  pages.splice(to, 0, moved as EPage);
  return { ...doc, pages };
}

export function deletePage(doc: EDoc, pageId: string): EDoc {
  const extra = { ...doc.extra };
  if (extra.home === pageId) delete extra.home;
  return { ...doc, extra, pages: doc.pages.filter((p) => p.id !== pageId) };
}

export function addWidget(
  doc: EDoc,
  pageId: string,
  type: string,
  size: { w: number; h: number },
  options: Options = {}
): { doc: EDoc; widgetId: string } | null {
  const page = findPage(doc, pageId);
  if (!page) return null;
  const spot = findFree(size, page.widgets.map((w) => w.at), doc.grid);
  if (!spot) return null;
  const widgetId = uniqueId(type, page.widgets.map((w) => w.id));
  const widget: EWidget = { id: widgetId, type, at: spot, show: 'both', options: { ...options } };
  return { doc: mapPage(doc, pageId, (p) => ({ ...p, widgets: [...p.widgets, widget] })), widgetId };
}

export function removeWidget(doc: EDoc, pageId: string, widgetId: string): EDoc {
  return mapPage(doc, pageId, (p) => ({ ...p, widgets: p.widgets.filter((w) => w.id !== widgetId) }));
}

/** Copies a widget into the first free spot of its size. Null when the page has no room. */
export function duplicateWidget(doc: EDoc, pageId: string, widgetId: string): { doc: EDoc; widgetId: string } | null {
  const page = findPage(doc, pageId);
  const src = page?.widgets.find((w) => w.id === widgetId);
  if (!page || !src) return null;
  const spot = findFree({ w: src.at.w, h: src.at.h }, page.widgets.map((w) => w.at), doc.grid);
  if (!spot) return null;
  const id = uniqueId(src.type, page.widgets.map((w) => w.id));
  const copy: EWidget = { ...src, id, at: spot, options: { ...src.options } };
  delete copy.portrait;
  return { doc: mapPage(doc, pageId, (p) => ({ ...p, widgets: [...p.widgets, copy] })), widgetId: id };
}

export function setWidgetOptions(doc: EDoc, pageId: string, widgetId: string, options: Options): EDoc {
  return mapPage(doc, pageId, (p) => ({
    ...p,
    widgets: p.widgets.map((w) => (w.id === widgetId ? { ...w, options } : w))
  }));
}

/** Applies new landscape rects (the result of a move, resize or swap) to the widgets of one page. */
export function setWidgetRects(doc: EDoc, pageId: string, rects: ReadonlyArray<{ id: string; rect: Rect }>): EDoc {
  const byId = new Map(rects.map((r) => [r.id, r.rect]));
  return mapPage(doc, pageId, (p) => ({
    ...p,
    widgets: p.widgets.map((w) => {
      const r = byId.get(w.id);
      return r ? { ...w, at: clampRect(r, doc.grid) } : w;
    })
  }));
}
