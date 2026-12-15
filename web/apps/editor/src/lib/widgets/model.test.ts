import { describe, expect, it } from 'vitest';
import { categories, manifestOf, manifests } from '../catalog';
import { hashFor, groupByCategory, optionRows, previewLayoutFor, selectedFromHash, stepIndex } from './model';

describe('groupByCategory', () => {
  it('keeps every manifest once, in category order, without empty groups', () => {
    const g = groupByCategory(manifests);
    expect(g.flatMap((x) => x.items).length).toBe(manifests.length);
    const order = g.map((x) => categories.indexOf(x.category));
    expect(order).toEqual([...order].sort((a, b) => a - b));
    expect(g.every((x) => x.items.length > 0)).toBe(true);
    expect(groupByCategory([])).toEqual([]);
  });
});

describe('selection in the hash', () => {
  it('round trips a known type', () => {
    expect(hashFor('clock')).toBe('#/widgets?w=clock');
    expect(selectedFromHash(hashFor('clock'))).toBe('clock');
  });
  it('ignores unknown types, missing queries and other routes', () => {
    expect(selectedFromHash('#/widgets?w=nope')).toBeNull();
    expect(selectedFromHash('#/widgets')).toBeNull();
    expect(selectedFromHash('')).toBeNull();
    expect(hashFor(null)).toBe('#/widgets');
  });
});

describe('previewLayoutFor', () => {
  it('places one widget at the default size on a grid of exactly that size', () => {
    const m = manifestOf('clock');
    if (!m) throw new Error('clock manifest missing');
    const l = previewLayoutFor(m) as { grid: { cols: number; rows: number }; pages: Array<{ widgets: Array<{ type: string; at: Record<string, number> }> }> };
    expect(l.grid).toEqual({ cols: m.size.default[0], rows: m.size.default[1] });
    expect(l.pages).toHaveLength(1);
    expect(l.pages[0]?.widgets).toHaveLength(1);
    expect(l.pages[0]?.widgets[0]).toMatchObject({ type: 'clock', at: { x: 0, y: 0, w: m.size.default[0], h: m.size.default[1] } });
  });
  it('works for every manifest', () => {
    for (const m of manifests) expect(() => previewLayoutFor(m), m.type).not.toThrow();
  });
});

describe('optionRows', () => {
  it('lists basic options before advanced ones and states defaults from the schema', () => {
    const rows = optionRows(manifestOf('clock')!);
    expect(rows.map((r) => r.key)).toEqual(['seconds', 'date']);
    expect(rows.find((r) => r.key === 'date')?.value).toBe('On');
    expect(rows.find((r) => r.key === 'seconds')?.value).toBe('Off');
  });
  it('names select defaults by their label and reports empty fields as null', () => {
    const rows = optionRows(manifestOf('metric')!);
    expect(rows.find((r) => r.key === 'metric')?.value).toBe('CPU usage');
    expect(rows.find((r) => r.key === 'warnAt')?.value).toBeNull();
    const first = rows.findIndex((r) => r.advanced);
    expect(rows.slice(first).every((r) => r.advanced)).toBe(true);
  });
});

describe('stepIndex', () => {
  it('moves within bounds and ignores other keys', () => {
    expect(stepIndex('ArrowDown', 0, 3)).toBe(1);
    expect(stepIndex('ArrowDown', 2, 3)).toBe(2);
    expect(stepIndex('ArrowUp', 0, 3)).toBe(0);
    expect(stepIndex('Home', 2, 3)).toBe(0);
    expect(stepIndex('End', 0, 3)).toBe(2);
    expect(stepIndex('a', 0, 3)).toBeNull();
    expect(stepIndex('ArrowDown', 0, 0)).toBeNull();
  });
});
