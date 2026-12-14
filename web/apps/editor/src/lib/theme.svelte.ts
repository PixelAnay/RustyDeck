import { applyTheme, loadPref, resolveTheme, savePref, type ThemeName, type ThemePref } from './theme';

const QUERY = '(prefers-color-scheme: dark)';

/** Reactive theme preference. "system" tracks prefers-color-scheme live. */
class ThemeState {
  pref = $state<ThemePref>('system');
  systemDark = $state(false);
  resolved = $derived<ThemeName>(resolveTheme(this.pref, this.systemDark));

  /** Reads storage and the media query, applies the theme, and keeps following the OS. */
  init(): void {
    const media = window.matchMedia(QUERY);
    this.systemDark = media.matches;
    this.pref = loadPref(safeStorage());
    media.addEventListener('change', (event) => {
      this.systemDark = event.matches;
      this.apply();
    });
    this.apply();
  }

  set(pref: ThemePref): void {
    this.pref = pref;
    savePref(safeStorage(), pref);
    this.apply();
  }

  private apply(): void {
    applyTheme(document.documentElement, resolveTheme(this.pref, this.systemDark));
  }
}

function safeStorage(): Storage | null {
  try {
    return window.localStorage;
  } catch {
    return null;
  }
}

export const theme = new ThemeState();
