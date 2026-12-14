import { describe, expect, it } from 'vitest';
import {
  addPage,
  addWidget,
  deletePage,
  duplicateWidget,
  movePage,
  parseLayout,
  removeWidget,
  renamePage,
  serializeLayout,
  setPageHidden,
  setWidgetOptions,
  setWidgetRects,
  type EDoc
} from './layout';

const base = (): EDoc =>
  parseLayout({
    schema: 1,
    home: 'a',
    grid: { cols: 12, rows: 6 },
    pages: [
      { id: 'a', title: 'A', widgets: [{ id: 'clock', type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 } }] },
      { id: 'b', title: 'B', widgets: [] },
      { id: 'c', title: 'C', widgets: [] }
    ]
  });

describe('parseLayout', () => {
  it('doubles an old 6 x 3 layout onto the 12 x 6 grid and moves flat fields into options', () => {
    const doc = parseLayout({ pages: [{ id: 'p', title: 'P', widgets: [{ id: 'n', type: 'net', x: 1, y: 1, w: 2, h: 1, topic: 'sys.net', label: 'Net' }] }] });
    expect(doc.grid).toEqual({ cols: 12, rows: 6 });
    expect(doc.pages[0]?.widgets[0]).toMatchObject({ at: { x: 2, y: 2, w: 4, h: 2 }, options: { topic: 'sys.net', label: 'Net' } });
  });

  it('keeps coordinates of a declared grid and of layouts larger than the old area', () => {
    const declared = parseLayout({ grid: { cols: 18, rows: 8 }, pages: [{ id: 'p', widgets: [{ type: 'clock', at: [1, 1, 2, 2] }] }] });
    expect(declared.grid).toEqual({ cols: 18, rows: 8 });
    expect(declared.pages[0]?.widgets[0]?.at).toEqual({ x: 1, y: 1, w: 2, h: 2 });
    const big = parseLayout({ pages: [{ id: 'p', widgets: [{ type: 'clock', x: 0, y: 0, w: 8, h: 2 }] }] });
    expect(big.grid.cols).toBe(12);
    expect(big.pages[0]?.widgets[0]?.at.w).toBe(8);
  });

  it('survives garbage and keeps unknown keys through a round trip', () => {
    expect(parseLayout(null).pages).toEqual([]);
    const doc = parseLayout({ schema: 1, home: 'a', theme: 'x', pages: [{ id: 'a', idleReturnSec: 30, widgets: ['junk', { type: '' }] }] });
    const out = serializeLayout(doc) as { theme: string; home: string; pages: Array<{ idleReturnSec: number; widgets: unknown[] }> };
    expect(out.theme).toBe('x');
    expect(out.home).toBe('a');
    expect(out.pages[0]?.idleReturnSec).toBe(30);
    expect(out.pages[0]?.widgets).toEqual([]);
  });

  it('makes duplicate ids unique', () => {
    const doc = parseLayout({ pages: [{ id: 'a', widgets: [{ id: 'x', type: 'clock', at: [0, 0, 1, 1] }, { id: 'x', type: 'clock', at: [1, 0, 1, 1] }] }, { id: 'a', widgets: [] }] });
    expect(new Set(doc.pages.map((p) => p.id)).size).toBe(2);
    expect(new Set(doc.pages[0]?.widgets.map((w) => w.id)).size).toBe(2);
  });
});

describe('serializeLayout', () => {
  it('writes no null, no empty options and only non-default fields', () => {
    const doc = setWidgetOptions(base(), 'a', 'clock', { seconds: true, label: null, gone: undefined });
    const w = (serializeLayout(doc).pages as Array<{ widgets: Array<Record<string, unknown>> }>)[0]?.widgets[0];
    expect(w).toEqual({ id: 'clock', type: 'clock', at: { x: 0, y: 0, w: 4, h: 2 }, options: { seconds: true } });
  });
});

describe('widget operations', () => {
  it('adds into the first free spot and refuses when the page is full', () => {
    const added = addWidget(base(), 'a', 'metric', { w: 4, h: 3 });
    expect(added?.doc.pages[0]?.widgets[1]?.at).toEqual({ x: 4, y: 0, w: 4, h: 3 });
    expect(addWidget(base(), 'a', 'metric', { w: 13, h: 1 })).toBeNull();
    expect(addWidget(base(), 'zzz', 'metric', { w: 1, h: 1 })).toBeNull();
  });

  it('gives each new widget of a type its own id', () => {
    const one = addWidget(base(), 'a', 'clock', { w: 2, h: 2 });
    expect(one?.widgetId).toBe('clock-2');
  });

  it('duplicates next to the original with a new id and without a portrait rect', () => {
    const copy = duplicateWidget(base(), 'a', 'clock');
    const widgets = copy?.doc.pages[0]?.widgets ?? [];
    expect(widgets).toHaveLength(2);
    expect(widgets[1]?.id).not.toBe('clock');
    expect(widgets[1]?.at).toEqual({ x: 4, y: 0, w: 4, h: 2 });
  });

  it('removes a widget and applies new rects', () => {
    expect(removeWidget(base(), 'a', 'clock').pages[0]?.widgets).toEqual([]);
    const moved = setWidgetRects(base(), 'a', [{ id: 'clock', rect: { x: 2, y: 1, w: 4, h: 2 } }]);
    expect(moved.pages[0]?.widgets[0]?.at).toEqual({ x: 2, y: 1, w: 4, h: 2 });
  });
});

describe('page operations', () => {
  it('adds a page with a unique id from its title and seeds widgets with unique ids', () => {
    const { doc, pageId } = addPage(base(), 'A', [
      { type: 'clock', at: { x: 0, y: 0, w: 2, h: 1 } },
      { type: 'clock', at: { x: 2, y: 0, w: 2, h: 1 } }
    ]);
    expect(pageId).toBe('a-2');
    expect(doc.pages[3]?.widgets.map((w) => w.id)).toEqual(['clock', 'clock-2']);
  });

  it('renames (ignoring blank names), hides and reorders', () => {
    expect(renamePage(base(), 'a', '  Desk ').pages[0]?.title).toBe('Desk');
    expect(renamePage(base(), 'a', '   ')).toEqual(base());
    expect(setPageHidden(base(), 'b', true).pages[1]?.hidden).toBe(true);
    expect(movePage(base(), 'a', 2).pages.map((p) => p.id)).toEqual(['b', 'c', 'a']);
    expect(movePage(base(), 'c', -5).pages.map((p) => p.id)).toEqual(['c', 'a', 'b']);
    const same = base();
    expect(movePage(same, 'a', 0)).toBe(same);
  });

  it('deletes a page and clears `home` when it pointed at it', () => {
    const doc = deletePage(base(), 'a');
    expect(doc.pages.map((p) => p.id)).toEqual(['b', 'c']);
    expect(doc.extra.home).toBeUndefined();
    expect(deletePage(base(), 'b').extra.home).toBe('a');
  });
});
