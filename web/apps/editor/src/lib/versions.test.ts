import { describe, expect, it } from 'vitest';
import { parseLayout } from './layout';
import { FOLD_MS, MAX_VERSIONS, VersionStore, type KeyValueStorage } from './versions';
import { isReadyMessage, layoutMessage, PREVIEW_MESSAGE } from './preview';

function memory(): KeyValueStorage & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return { data, getItem: (k) => data.get(k) ?? null, setItem: (k, v) => void data.set(k, v) };
}
const docWith = (title: string) => parseLayout({ grid: { cols: 12, rows: 6 }, pages: [{ id: 'a', title, widgets: [] }] });

describe('VersionStore', () => {
  it('records newest first and skips an identical layout', () => {
    let now = 0;
    const store = new VersionStore(memory(), 'k', () => now);
    store.record(docWith('one'));
    now = FOLD_MS * 2;
    store.record(docWith('two'));
    store.record(docWith('two'));
    const list = store.list();
    expect(list).toHaveLength(2);
    expect((list[0]?.layout.pages as Array<{ title: string }>)[0]?.title).toBe('two');
  });

  it('folds saves that are close together into one entry', () => {
    let now = 1000;
    const store = new VersionStore(memory(), 'k', () => now);
    store.record(docWith('one'));
    now += 5_000;
    store.record(docWith('two'));
    expect(store.list()).toHaveLength(1);
    expect(store.list()[0]?.at).toBe(6000);
  });

  it('keeps at most 20 versions', () => {
    let now = 0;
    const store = new VersionStore(memory(), 'k', () => now);
    for (let i = 0; i < 30; i++) {
      now += FOLD_MS + 1;
      store.record(docWith(`v${i}`));
    }
    expect(store.list()).toHaveLength(MAX_VERSIONS);
    expect((store.list()[0]?.layout.pages as Array<{ title: string }>)[0]?.title).toBe('v29');
  });

  it('survives missing storage, broken JSON and a throwing setItem', () => {
    expect(new VersionStore(null, 'k').list()).toEqual([]);
    expect(new VersionStore(null, 'k').record(docWith('x'))).toHaveLength(1);
    const broken = memory();
    broken.data.set('k', '{not json');
    expect(new VersionStore(broken, 'k').list()).toEqual([]);
    const full: KeyValueStorage = { getItem: () => null, setItem: () => { throw new Error('quota'); } };
    expect(() => new VersionStore(full, 'k').record(docWith('x'))).not.toThrow();
  });
});

describe('preview protocol', () => {
  it('uses the message names the panel listens for', () => {
    expect(PREVIEW_MESSAGE).toBe('rustydeck.preview.layout');
    expect(layoutMessage({ pages: [] })).toEqual({ type: 'rustydeck.preview.layout', layout: { pages: [] } });
  });

  it('accepts ready only from the preview frame on the same origin', () => {
    const frame = {};
    const ready = { type: 'rustydeck.preview.ready' };
    expect(isReadyMessage({ origin: 'http://a', source: frame, data: ready }, frame, 'http://a')).toBe(true);
    expect(isReadyMessage({ origin: 'http://evil', source: frame, data: ready }, frame, 'http://a')).toBe(false);
    expect(isReadyMessage({ origin: 'http://a', source: {}, data: ready }, frame, 'http://a')).toBe(false);
    expect(isReadyMessage({ origin: 'http://a', source: frame, data: { type: 'other' } }, frame, 'http://a')).toBe(false);
    expect(isReadyMessage({ origin: 'http://a', source: frame, data: null }, frame, 'http://a')).toBe(false);
  });
});
