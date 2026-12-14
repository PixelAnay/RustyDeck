import { describe, expect, it } from 'vitest';
import { categories, filterCatalog, fold, initialOptions, manifestOf, manifests, pendingNeeds } from './catalog';
import { t } from './i18n';
import { templates } from './templates';
import { findConflicts } from '@rustydeck/grid';
import { PLANNED_TYPES } from './catalog-more';
import registrySource from '../../../panel/src/widgets/registry.ts?raw';

const names = (q: string, category: Parameters<typeof filterCatalog>[1]['category'] = 'all') =>
  filterCatalog(manifests, { query: q, category }).map((m) => m.type);

describe('catalog', () => {
  it('lists every widget type the panel registry defines', () => {
    const registered = [...registrySource.matchAll(/type: '([a-z-]+)'/g)].map((m) => m[1]);
    expect(registered.filter((type) => !manifests.some((m) => m.type === type))).toEqual([]);
  });

  it('lists a type the panel does not register yet only while it is planned', () => {
    const registered = new Set([...registrySource.matchAll(/type: '([a-z-]+)'/g)].map((m) => m[1]));
    const extra = manifests.map((m) => m.type).filter((type) => !registered.has(type));
    expect(extra.filter((type) => !PLANNED_TYPES.includes(type))).toEqual([]);
  });

  it('has one manifest per type', () => {
    expect(new Set(manifests.map((m) => m.type)).size).toBe(manifests.length);
  });

  it('has a name, a description and a sane size for every widget', () => {
    for (const m of manifests) {
      expect(t(m.name)).not.toBe('');
      expect(t(m.description)).not.toBe('');
      expect(m.size.min[0]).toBeLessThanOrEqual(m.size.default[0]);
      expect(m.size.default[0]).toBeLessThanOrEqual(m.size.max[0]);
      expect(m.size.min[1]).toBeLessThanOrEqual(m.size.default[1]);
      expect(m.size.default[1]).toBeLessThanOrEqual(m.size.max[1]);
      expect(categories).toContain(m.category);
    }
  });

  it('keeps UI text free of em dashes', () => {
    const texts = manifests.flatMap((m) => [t(m.name), t(m.description), ...m.needs.map((n) => t(n.text))]);
    expect(texts.join(' ')).not.toContain('\u2014');
  });
});

describe('search', () => {
  it('returns everything for an empty query and narrows by category', () => {
    expect(names('')).toHaveLength(manifests.length);
    expect(names('', 'media').sort()).toEqual(['audio-mixer', 'now-playing', 'volume']);
  });

  it('matches name, type id and keywords, ignoring case and accents', () => {
    expect(names('NOW PLAYING')).toEqual(['now-playing']);
    expect(names('spotify')).toEqual(['now-playing']);
    expect(names('wifi')).toEqual(['net']);
    expect(names('horloge')).toEqual(['clock']);
    expect(fold('Caf\u00e9')).toBe('cafe');
  });

  it('requires every word to match (AND)', () => {
    expect(names('cpu gauge')).toEqual(['metric']);
    expect(names('cpu volume')).toEqual([]);
  });

  it('combines a query with a category', () => {
    expect(names('cpu', 'media')).toEqual([]);
    expect(names('cpu', 'computer')).toContain('metric');
  });
});

describe('needs', () => {
  it('drops a setup need once its option is filled in', () => {
    const note = manifestOf('note');
    expect(note && pendingNeeds(note, {}).map((n) => n.kind)).toEqual(['setup']);
    expect(note && pendingNeeds(note, { text: '  ' })).toHaveLength(1);
    expect(note && pendingNeeds(note, { text: 'Hi' })).toHaveLength(0);
    const value = manifestOf('value');
    expect(value && pendingNeeds(value, { key: 'build' })).toHaveLength(0);
  });

  it('keeps permission and internet badges that setup cannot clear', () => {
    const weather = manifestOf('weather');
    expect(weather && pendingNeeds(weather, { units: 'F' }).map((n) => n.kind)).toEqual(['internet']);
  });

  it('starts a metric with a usable value', () => {
    const m = manifestOf('metric');
    expect(m && initialOptions(m)).toMatchObject({ metric: 'sys.cpu.usage' });
  });
});

describe('page templates', () => {
  it('use known widget types and fit the 12 x 6 grid without overlap', () => {
    for (const tpl of templates) {
      const items = tpl.widgets.map((w, i) => ({ id: String(i), rect: w.at }));
      expect(findConflicts(items, { cols: 12, rows: 6 })).toEqual([]);
      for (const w of tpl.widgets) {
        const m = manifestOf(w.type);
        expect(m).toBeDefined();
        expect(w.at.w).toBeGreaterThanOrEqual(m?.size.min[0] ?? 0);
        expect(w.at.h).toBeGreaterThanOrEqual(m?.size.min[1] ?? 0);
        expect(m && pendingNeeds(m, w.options ?? {}).filter((n) => n.kind === 'setup')).toEqual([]);
      }
    }
  });
});
