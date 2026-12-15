// Hands the `phone.care` topic (docs/topics-phone.md) to the Android shell: care settings go to setCareSettings, the three kiosk
// flags go to setStartOnBoot, setHomeApp and setPinned. Browsers have no bridge, so nothing happens there. An agent without the
// `phone` section never publishes the topic, and then nothing is called either.
import type { Session } from '../store/session';

type Loose = Record<string, unknown>;

const KIOSK = ['startOnBoot', 'homeApp', 'pinned'] as const;
type KioskKey = (typeof KIOSK)[number];

const KIOSK_CALL: Record<KioskKey, string> = { startOnBoot: 'setStartOnBoot', homeApp: 'setHomeApp', pinned: 'setPinned' };

export interface PhoneCareOptions {
  /** Wait this long for more changes before applying one. */
  debounceMs?: number;
  setTimer?: (fn: () => void, ms: number) => unknown;
  clearTimer?: (id: unknown) => void;
}

function call(bridge: Loose, name: string, ...args: unknown[]): unknown {
  const fn = bridge[name];
  if (typeof fn !== 'function') return undefined;
  try {
    return (fn as (...a: unknown[]) => unknown).apply(bridge, args);
  } catch {
    return undefined;
  }
}

function same(a: unknown, b: unknown): boolean {
  return JSON.stringify(a) === JSON.stringify(b);
}

/** Start following the topic. Returns a function that stops it. */
export function startPhoneCare(session: Pick<Session, 'topic'>, bridge: unknown, opts: PhoneCareOptions = {}): () => void {
  if (bridge === null || typeof bridge !== 'object') return () => undefined;
  const b = bridge as Loose;
  const delay = opts.debounceMs ?? 400;
  const setTimer = opts.setTimer ?? ((fn, ms) => setTimeout(fn, ms));
  const clearTimer = opts.clearTimer ?? ((id) => clearTimeout(id as ReturnType<typeof setTimeout>));

  let timer: unknown = null;
  let pending: Loose | null = null;
  let lastCare: Loose | null = null;
  const lastKiosk: Partial<Record<KioskKey, boolean>> = {};

  function apply(): void {
    timer = null;
    const value = pending;
    pending = null;
    if (!value) return;
    const care: Loose = {};
    for (const [k, v] of Object.entries(value)) {
      if ((KIOSK as readonly string[]).includes(k)) continue;
      care[k] = v;
    }
    let changed = false;
    if (Object.keys(care).length > 0 && !same(care, lastCare)) {
      // Only the keys that differ from the last push go over, so one edit is one small merge in the shell.
      const diff: Loose = {};
      for (const [k, v] of Object.entries(care)) if (!lastCare || !same(lastCare[k], v)) diff[k] = v;
      if (call(b, 'setCareSettings', JSON.stringify(diff)) !== false) {
        lastCare = { ...(lastCare ?? {}), ...care };
        changed = true;
      }
    }
    for (const k of KIOSK) {
      const v = value[k];
      if (typeof v !== 'boolean' || lastKiosk[k] === v) continue;
      lastKiosk[k] = v;
      call(b, KIOSK_CALL[k], v);
    }
    // The page watches pc.locked only while lockNight is on, and it re-reads that setting when care reports in.
    if (changed) {
      const cb = (window as unknown as { rustydeck?: { onCare?: (s: unknown) => void } }).rustydeck?.onCare;
      const state = call(b, 'careState');
      if (typeof cb === 'function' && state !== undefined) {
        try {
          cb(state);
        } catch {
          // A broken listener must not stop the next apply.
        }
      }
    }
  }

  const off = session.topic<unknown>('phone.care').subscribe((s) => {
    if (s.status !== 'live' && s.status !== 'stale') return;
    const v = s.value;
    if (v === null || typeof v !== 'object' || Array.isArray(v)) return;
    pending = v as Loose;
    if (timer !== null) clearTimer(timer);
    timer = setTimer(apply, delay);
  });

  return () => {
    off();
    if (timer !== null) clearTimer(timer);
    timer = null;
    pending = null;
  };
}
