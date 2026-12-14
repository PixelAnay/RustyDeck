export type ThemePref = 'system' | 'paper' | 'graphite' | 'black';
export type ThemeName = Exclude<ThemePref, 'system'>;

export const THEME_PREFS: readonly ThemePref[] = ['system', 'paper', 'graphite', 'black'];
export const STORAGE_KEY = 'rustydeck.editor.theme';

export function isThemePref(value: unknown): value is ThemePref {
  return typeof value === 'string' && (THEME_PREFS as readonly string[]).includes(value);
}

/** System follows prefers-color-scheme: dark maps to Graphite, light to Paper (DESIGN.md 3.4). */
export function resolveTheme(pref: ThemePref, systemDark: boolean): ThemeName {
  if (pref === 'system') return systemDark ? 'graphite' : 'paper';
  return pref;
}

export interface KeyValueStore {
  getItem(key: string): string | null;
  setItem(key: string, value: string): void;
}

export function loadPref(store: KeyValueStore | null): ThemePref {
  try {
    const value = store?.getItem(STORAGE_KEY);
    return isThemePref(value) ? value : 'system';
  } catch {
    // Storage can be blocked by browser privacy settings; the default is fine.
    return 'system';
  }
}

export function savePref(store: KeyValueStore | null, pref: ThemePref): void {
  try {
    store?.setItem(STORAGE_KEY, pref);
  } catch {
    // Not persisting is acceptable; the choice still applies for this session.
  }
}

export function applyTheme(root: { dataset: DOMStringMap }, theme: ThemeName): void {
  root.dataset.theme = theme;
}
