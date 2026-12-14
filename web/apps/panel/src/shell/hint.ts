import { writable, type Writable } from '@rustydeck/sdk';

export type HintKind = 'info' | 'ok' | 'warn' | 'crit';

/** One short message at the top of the panel, hidden after a few seconds. A timer exists only while a hint is showing. */
export function createHints(ms = 5000): { current: Writable<{ text: string; kind: HintKind } | null>; show(text: string, kind?: HintKind): void; hide(): void } {
  const current = writable<{ text: string; kind: HintKind } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  const hide = (): void => {
    clearTimeout(timer);
    current.set(null);
  };
  return {
    current,
    hide,
    show(text, kind = 'info') {
      clearTimeout(timer);
      current.set({ text, kind });
      timer = setTimeout(hide, ms);
    }
  };
}