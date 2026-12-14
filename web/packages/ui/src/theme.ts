export const THEMES = ['graphite', 'paper', 'black'] as const;
export type ThemeName = (typeof THEMES)[number];
/** Dark by default: the panel is on for hours next to a lit screen (DESIGN.md section 2). */
export const DEFAULT_PANEL_THEME: ThemeName = 'graphite';

export function isThemeName(value: unknown): value is ThemeName {
  return typeof value === 'string' && (THEMES as readonly string[]).includes(value);
}

/** Maps a user choice ("system" is editor only) to a built-in theme. Unknown values fall back. */
export function resolveTheme(choice: string | null | undefined, prefersDark: boolean, fallback: ThemeName = DEFAULT_PANEL_THEME): ThemeName {
  if (choice === 'system') return prefersDark ? 'graphite' : 'paper';
  return isThemeName(choice) ? choice : fallback;
}

export function applyTheme(name: ThemeName, root: HTMLElement = document.documentElement): void {
  root.setAttribute('data-theme', name);
}
