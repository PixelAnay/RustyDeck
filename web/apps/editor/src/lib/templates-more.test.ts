import { describe, expect, it } from 'vitest';
import { findConflicts, inBounds } from '@rustydeck/grid';
import { manifestOf, pendingNeeds } from './catalog';
import { t } from './i18n';
import { addPage, parseLayout, serializeLayout } from './layout';
import { allTemplates, findTemplate, templates } from './templates';
import { moreTemplates } from './templates-more';

const GRID = { cols: 12, rows: 6 };
const WIDGETS = ['audio-mixer', 'microphone', 'processes', 'gpu', 'on-air', 'pc-apps', 'power', 'rules', 'checklist', 'pomodoro', 'timer', 'analog-clock', 'world-clock', 'month', 'home-assistant', 'mqtt', 'obs', 'github', 'calendar', 'feeds', 'ai-claude-code', 'ai-codex'];

describe('P1, AI and Work templates', () => {
  it('ships the planned pages after the P0 ones', () => {
    expect(moreTemplates.map((x) => x.id)).toEqual(['processes', 'music', 'focus', 'dashboard', 'feeds', 'planner', 'automation', 'audio-deck', 'nightstand', 'daily', 'ai', 'work']);
    expect(allTemplates.map((x) => x.id)).toEqual([...templates.map((x) => x.id), ...moreTemplates.map((x) => x.id)]);
    expect(findTemplate('work')?.requires).toContain('github');
  });
  it('has unique ids, plain text and no em dash', () => {
    expect(new Set(allTemplates.map((x) => x.id)).size).toBe(allTemplates.length);
    for (const tpl of moreTemplates) for (const key of [tpl.name, tpl.description, tpl.title] as const) expect(t(key)).not.toMatch(/^$|\u2014/);
  });
  it('has a catalog entry for every widget the templates and plugins name', () => {
    for (const type of WIDGETS) {
      const m = manifestOf(type);
      expect(m, type).toBeDefined();
      expect(t(m!.name)).not.toBe('');
      expect(m!.size.min[0]).toBeLessThanOrEqual(m!.size.default[0]);
      expect(m!.size.default[1]).toBeLessThanOrEqual(m!.size.max[1]);
    }
  });

  for (const tpl of moreTemplates) {
    describe(tpl.id, () => {
      it('uses catalog widgets inside the grid and their size limits, without overlap', () => {
        for (const w of tpl.widgets) {
          const m = manifestOf(w.type);
          expect(m, `unknown widget ${w.type}`).toBeDefined();
          expect(inBounds(w.at, GRID)).toBe(true);
          expect(w.at.w).toBeGreaterThanOrEqual(m?.size.min[0] ?? 99);
          expect(w.at.h).toBeGreaterThanOrEqual(m?.size.min[1] ?? 99);
          expect(w.at.w).toBeLessThanOrEqual(m?.size.max[0] ?? 0);
          expect(w.at.h).toBeLessThanOrEqual(m?.size.max[1] ?? 0);
        }
        expect(findConflicts(tpl.widgets.map((w, i) => ({ id: String(i), rect: w.at })), GRID)).toEqual([]);
      });
      it('sets only defined options with allowed values', () => {
        for (const w of tpl.widgets) {
          for (const [key, value] of Object.entries(w.options ?? {})) {
            const schema = manifestOf(w.type)?.options.find((o) => o.key === key);
            expect(schema, `${w.type} has no option ${key}`).toBeDefined();
            if (schema?.choices) expect(schema.choices.map((c) => c.value)).toContain(value);
          }
        }
      });
      it('needs setup only for the plugins it names', () => {
        const needsSetup = tpl.widgets.filter((w) => {
          const m = manifestOf(w.type);
          return m && pendingNeeds(m, w.options ?? {}).some((n) => n.kind === 'setup');
        });
        if ((tpl.requires ?? []).length === 0) expect(needsSetup).toEqual([]);
        for (const w of needsSetup) expect(tpl.requires, w.type).toContain(w.type);
      });
      it('has one clearly largest widget', () => {
        const areas = tpl.widgets.map((w) => w.at.w * w.at.h).sort((a, b) => b - a);
        expect(areas[0]).toBeGreaterThan(areas[1] ?? 0);
      });
      it('survives being added as a page and read back', () => {
        const { doc } = addPage(parseLayout({ schema: 1, grid: GRID, pages: [] }), t(tpl.title), tpl.widgets);
        const again = parseLayout(serializeLayout(doc));
        expect(again.pages[0]?.widgets.map((w) => w.type)).toEqual(tpl.widgets.map((w) => w.type));
      });
    });
  }
});
