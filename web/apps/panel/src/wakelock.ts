// Screen Wake Lock for the browser panel, so a tablet on a desk does not dim. Feature detected: Chromium 80 has no
// `navigator.wakeLock` (it arrived in 84), and it only works in a secure context. Everything here degrades to "off".

interface Sentinel {
  release(): Promise<void>;
}
interface WakeLockApi {
  request(type: 'screen'): Promise<Sentinel>;
}

export type WakeState = 'unsupported' | 'idle' | 'active' | 'denied';

export interface WakeLockHandle {
  state(): WakeState;
  /** Requests the lock and keeps it across tab switches. */
  start(): void;
  stop(): void;
}

export interface WakeLockEnv {
  nav: { wakeLock?: WakeLockApi };
  doc: Pick<Document, 'addEventListener' | 'removeEventListener' | 'visibilityState'>;
}

export function wakeLockSupported(nav: { wakeLock?: unknown } = navigator): boolean {
  return typeof nav.wakeLock === 'object' && nav.wakeLock !== null && typeof (nav.wakeLock as { request?: unknown }).request === 'function';
}

export function createWakeLock(env: WakeLockEnv = { nav: navigator as unknown as WakeLockEnv['nav'], doc: document }, onState?: (s: WakeState) => void): WakeLockHandle {
  let state: WakeState = wakeLockSupported(env.nav) ? 'idle' : 'unsupported';
  let sentinel: Sentinel | null = null;
  let wanted = false;
  let pending = false;

  const set = (s: WakeState): void => {
    if (state === s) return;
    state = s;
    onState?.(s);
  };

  async function acquire(): Promise<void> {
    if (!wanted || sentinel || pending || state === 'unsupported' || env.doc.visibilityState !== 'visible') return;
    pending = true;
    try {
      const s = await (env.nav.wakeLock as WakeLockApi).request('screen');
      if (!wanted) {
        await s.release().catch(() => undefined);
      } else {
        sentinel = s;
        set('active');
      }
    } catch {
      // Refused (battery saver, permissions policy, insecure context). The next visibility change or touch tries again.
      set('denied');
    } finally {
      pending = false;
    }
  }

  // The browser drops the lock whenever the page is hidden, so it has to be asked for again on return.
  const onVisibility = (): void => {
    if (env.doc.visibilityState === 'visible') {
      sentinel = null;
      void acquire();
    }
  };
  // A refusal can come from missing user activation on some browsers; the first touch is a safe retry.
  const onTouch = (): void => {
    if (state === 'denied' || (state === 'idle' && wanted)) void acquire();
  };

  return {
    state: () => state,
    start() {
      if (wanted || state === 'unsupported') return;
      wanted = true;
      env.doc.addEventListener('visibilitychange', onVisibility);
      env.doc.addEventListener('pointerdown', onTouch);
      void acquire();
    },
    stop() {
      wanted = false;
      env.doc.removeEventListener('visibilitychange', onVisibility);
      env.doc.removeEventListener('pointerdown', onTouch);
      const s = sentinel;
      sentinel = null;
      if (s) void s.release().catch(() => undefined);
      set(state === 'unsupported' ? 'unsupported' : 'idle');
    }
  };
}
