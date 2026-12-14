import { describe, expect, it } from 'vitest';
import {
  STORAGE_KEY, applyTheme, isThemePref, loadPref, resolveTheme, savePref, type KeyValueStore
} from './theme';

function memoryStore(initial: Record<string, string> = {}): KeyValueStore & { data: Record<string, string> } {
  const data = { ...initial };
  return {
    data,
    getItem: (k) => (k in data ? (data[k] ?? null) : null),
    setItem: (k, v) => { data[k] = v; }
  };
}

describe('resolveTheme', () => {
  it('follows prefers-color-scheme for system', () => {
    expect(resolveTheme('system', true)).toBe('graphite');
    expect(resolveTheme('system', false)).toBe('paper');
  });
  it('lets an explicit choice win over the system', () => {
    expect(resolveTheme('black', false)).toBe('black');
    expect(resolveTheme('paper', true)).toBe('paper');
  });
});

describe('preference storage', () => {
  it('defaults to system when nothing or garbage is stored', () => {
    expect(loadPref(memoryStore())).toBe('system');
    expect(loadPref(memoryStore({ [STORAGE_KEY]: 'neon' }))).toBe('system');
    expect(loadPref(null)).toBe('system');
  });
  it('round trips a saved choice', () => {
    const store = memoryStore();
    savePref(store, 'graphite');
    expect(loadPref(store)).toBe('graphite');
  });
  it('survives a store that throws', () => {
    const broken: KeyValueStore = {
      getItem: () => { throw new Error('blocked'); },
      setItem: () => { throw new Error('blocked'); }
    };
    expect(loadPref(broken)).toBe('system');
    expect(() => savePref(broken, 'paper')).not.toThrow();
  });
  it('validates preference values', () => {
    expect(isThemePref('paper')).toBe(true);
    expect(isThemePref('light')).toBe(false);
    expect(isThemePref(3)).toBe(false);
  });
});

describe('applyTheme', () => {
  it('writes data-theme on the root', () => {
    const root = { dataset: {} as DOMStringMap };
    applyTheme(root, 'black');
    expect(root.dataset.theme).toBe('black');
  });
});
