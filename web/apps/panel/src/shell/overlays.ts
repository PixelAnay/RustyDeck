// Small stores for what floats above the pages: toasts and the "going to another page" card. A timer exists only while something shows.
import { get, writable, type Readable } from '@rustydeck/sdk';
import type { Notice } from './notify';

export interface ToastItem extends Notice {
  id: number;
}

export const MAX_TOASTS = 3;

export function createToasts(): { items: Readable<ToastItem[]>; push(n: Notice): number; dismiss(id: number): void; clear(): void } {
  const items = writable<ToastItem[]>([]);
  const timers = new Map<number, ReturnType<typeof setTimeout>>();
  let next = 1;
  const drop = (id: number): void => {
    clearTimeout(timers.get(id));
    timers.delete(id);
    items.update((l) => l.filter((t) => t.id !== id));
  };
  return {
    items,
    push(n) {
      const id = next++;
      items.update((l) => {
        const all = [...l, { ...n, id }];
        for (const old of all.slice(0, Math.max(0, all.length - MAX_TOASTS))) {
          clearTimeout(timers.get(old.id));
          timers.delete(old.id);
        }
        return all.slice(-MAX_TOASTS);
      });
      timers.set(id, setTimeout(() => drop(id), n.seconds * 1000));
      return id;
    },
    dismiss: drop,
    clear() {
      for (const t of timers.values()) clearTimeout(t);
      timers.clear();
      items.set([]);
    }
  };
}

export interface PageCard {
  page: string;
  secondsLeft: number;
}

/** One card at a time. When the countdown ends, `go` runs. `stay` cancels, `now` runs `go` at once. */
export function createPageCard(go: (page: string) => void): {
  card: Readable<PageCard | null>;
  start(page: string, seconds: number): void;
  stay(): void;
  now(): void;
} {
  const card = writable<PageCard | null>(null);
  let timer: ReturnType<typeof setInterval> | undefined;
  const stop = (): void => {
    clearInterval(timer);
    timer = undefined;
    card.set(null);
  };
  return {
    card,
    start(page, seconds) {
      stop();
      if (seconds <= 0) return go(page);
      let left = Math.ceil(seconds);
      card.set({ page, secondsLeft: left });
      timer = setInterval(() => {
        left -= 1;
        if (left <= 0) {
          stop();
          go(page);
        } else card.set({ page, secondsLeft: left });
      }, 1000);
    },
    stay: stop,
    now() {
      const page = get(card)?.page;
      stop();
      if (page) go(page);
    }
  };
}

