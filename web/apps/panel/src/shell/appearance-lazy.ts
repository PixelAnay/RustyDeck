// The appearance code (themes, custom CSS, fonts, overrides) is a separate chunk that loads right after the first paint, so
// it costs the entry bundle almost nothing. This stand-in has the same surface and forwards to the real controller once loaded.
import { writable } from '@rustydeck/sdk';
import type { AppearanceController, AppearanceOptions, AppearanceState } from './appearance';

const EMPTY: AppearanceState = {
  ap: { profile: {}, pages: {}, widgets: {}, themes: [], fonts: [] },
  pub: {},
  careBlack: false,
  loaded: { appearance: false, pub: false }
};

export function lazyAppearance(opts: AppearanceOptions, load: () => Promise<typeof import('./appearance')> = () => import('./appearance')): AppearanceController {
  const state = writable<AppearanceState>(EMPTY);
  let impl: AppearanceController | null = null;
  let care = false;
  let stopped = false;
  let off: (() => void) | null = null;
  void load().then(
    (m) => {
      if (stopped) return;
      impl = m.createAppearance(opts);
      if (care) impl.setCareBlack(true);
      off = impl.state.subscribe((s) => state.set(s));
    },
    // The chunk could not load: the panel keeps its default look.
    () => undefined
  );
  return {
    state,
    style: (page, widget) => impl?.style(page, widget) ?? '',
    contrast: (page, widget) => impl?.contrast(page, widget) ?? null,
    surface: (page, widget) => impl?.surface(page, widget) ?? 'card',
    setCareBlack: (on) => {
      care = on;
      impl?.setCareBlack(on);
    },
    prefs: () => impl?.prefs() ?? { hour12: undefined, tempUnit: 'C', language: undefined },
    stop: () => {
      stopped = true;
      off?.();
      impl?.stop();
    }
  };
}
