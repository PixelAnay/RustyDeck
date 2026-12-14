// A safe face for the Android bridge (web/packages/sdk/src/bridge.ts). The panel runs in browsers and in old shells where a
// method can be missing, and `@JavascriptInterface` methods return JSON text, so every call is guarded and parsed here.
import type { CareState } from '@rustydeck/sdk';

export interface Phone {
  vibrate(pattern: number[]): void;
  wake(): void;
  setNight(on: boolean): void;
  setPcLocked(on: boolean): void;
  careState(): CareState | null;
  /** True when phone care wants the PC lock state (care setting lockNight), or the shell cannot say. */
  lockNight(): boolean;
}

type Loose = Record<string, unknown> | null | undefined;

function call(bridge: Loose, name: string, ...args: unknown[]): unknown {
  const fn = bridge?.[name];
  if (typeof fn !== 'function') return undefined;
  try {
    return (fn as (...a: unknown[]) => unknown).apply(bridge, args);
  } catch {
    return undefined;
  }
}

export function parseCare(v: unknown): CareState | null {
  let o: unknown = v;
  if (typeof v === 'string') {
    try {
      o = JSON.parse(v);
    } catch {
      return null;
    }
  }
  if (o === null || typeof o !== 'object') return null;
  const r = o as Record<string, unknown>;
  const mode = r.mode === 'dim' || r.mode === 'night' || r.mode === 'standby' ? r.mode : 'active';
  return { mode, black: r.black === true, clock: r.clock === true };
}

export function phoneOf(bridge: unknown): Phone {
  const b = (bridge ?? null) as Loose;
  return {
    vibrate: (pattern) => void call(b, 'vibrate', JSON.stringify(pattern)),
    wake: () => void call(b, 'wake'),
    setNight: (on) => void call(b, 'setNight', on),
    setPcLocked: (on) => void call(b, 'setPcLocked', on),
    careState: () => parseCare(call(b, 'careState')),
    lockNight: () => {
      const v = call(b, 'careSettings');
      // A shell that cannot report its settings gets the lock state anyway; setPcLocked is cheap and ignored when lockNight is off.
      if (v === undefined) return typeof b?.setPcLocked === 'function';
      try {
        const o = (typeof v === 'string' ? JSON.parse(v) : v) as { lockNight?: unknown } | null;
        return o?.lockNight === true;
      } catch {
        return false;
      }
    }
  };
}

/** `pc.locked` is a bare boolean or an object with `locked`. Anything else is unknown (null), and unknown never counts as locked. */
export function lockedOf(v: unknown): boolean | null {
  if (typeof v === 'boolean') return v;
  if (v !== null && typeof v === 'object') {
    const r = v as Record<string, unknown>;
    if (typeof r.locked === 'boolean') return r.locked;
    if (typeof r.on === 'boolean') return r.on;
  }
  return null;
}


