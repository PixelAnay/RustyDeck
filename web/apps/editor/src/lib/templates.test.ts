import { describe, expect, it } from 'vitest';
import { findConflicts, inBounds } from '@rustydeck/grid';
import { manifestOf, pendingNeeds } from './catalog';
import { t } from './i18n';
import { addPage, parseLayout, serializeLayout } from './layout';
import { findTemplate, templates } from './templates';

const GRID = { cols: 12, rows: 6 };

describe('P0 page templates', () => {
  it('ships Home, System overview, Media desk and Desk clock after the blank page', () => {
    expect(templates.map((x) => x.id)).toEqual(['blank', 'home', 'system', 'media', 'clock']);
    expect(findTemplate('clock')).toBeDefined();
    expect(findTemplate('nope')).toBeUndefined();
  });

  it('has unique ids and plain text', () => {
    expect(new Set(templates.map((x) => x.id)).size).toBe(templates.length);
    for (const tpl of templates) {
      for (const key of [tpl.name, tpl.description, tpl.title] as const) {
        const text = t(key);
        expect(text).not.toBe('');
        expect(text).not.toContain('\u2014');
      }
    }
  });

  for (const tpl of templates.filter((x) => x.widgets.length > 0)) {
    describe(tpl.id, () => {
      it('uses only catalog widgets, inside the grid and their size limits', () => {
        for (const w of tpl.widgets) {
          const m = manifestOf(w.type);
          expect(m, `unknown widget ${w.type}`).toBeDefined();
          expect(inBounds(w.at, GRID)).toBe(true);
          expect(w.at.w).toBeGreaterThanOrEqual(m?.size.min[0] ?? 99);
          expect(w.at.h).toBeGreaterThanOrEqual(m?.size.min[1] ?? 99);
          expect(w.at.w).toBeLessThanOrEqual(m?.size.max[0] ?? 0);
          expect(w.at.h).toBeLessThanOrEqual(m?.size.max[1] ?? 0);
        }
      });

      it('has no overlapping widgets', () => {
        const items = tpl.widgets.map((w, i) => ({ id: String(i), rect: w.at }));
        expect(findConflicts(items, GRID)).toEqual([]);
      });

      it('sets only options the widget defines, with values it allows', () => {
        for (const w of tpl.widgets) {
          const m = manifestOf(w.type);
          for (const [key, value] of Object.entries(w.options ?? {})) {
            const schema = m?.options.find((o) => o.key === key);
            expect(schema, `${w.type} has no option ${key}`).toBeDefined();
            if (schema?.choices) expect(schema.choices.map((c) => c.value)).toContain(value);
            if (schema?.type === 'toggle') expect(typeof value).toBe('boolean');
          }
        }
      });

      it('needs no setup before it works', () => {
        for (const w of tpl.widgets) {
          const m = manifestOf(w.type);
          expect(m && pendingNeeds(m, w.options ?? {}).filter((n) => n.kind === 'setup')).toEqual([]);
        }
      });

      it('survives being added as a page and read back', () => {
        const base = parseLayout({ schema: 1, grid: GRID, pages: [] });
        const { doc } = addPage(base, t(tpl.title), tpl.widgets);
        const again = parseLayout(serializeLayout(doc));
        expect(again.pages[0]?.widgets.map((w) => w.type)).toEqual(tpl.widgets.map((w) => w.type));
        expect(again.pages[0]?.widgets.map((w) => w.at)).toEqual(tpl.widgets.map((w) => w.at));
      });
    });
  }

  it('gives each page one widget that is clearly the largest', () => {
    for (const tpl of templates.filter((x) => x.widgets.length > 1)) {
      const areas = tpl.widgets.map((w) => w.at.w * w.at.h).sort((a, b) => b - a);
      expect(areas[0], tpl.id).toBeGreaterThan(areas[1] ?? 0);
    }
  });
});