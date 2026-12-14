// Decides when the panel must show the pairing screen (browser) or the removed state (Android shell).
import { writable, type Readable } from '@rustydeck/sdk';
import type { Session } from '../store/session';
import type { ClientKind } from '../transport/types';

export type AccessView =
  | { state: 'ok' }
  /** Browser: pair with a code. `revoked` means it was paired before and the PC removed it. */
  | { state: 'pair'; reason: 'unpaired' | 'revoked' }
  /** Android shell: the PC revoked this phone and native code was asked to forget it. */
  | { state: 'removed'; pcName: string | null };

/** The part of the Android bridge used here. `pcs` returns JSON text (see bridge.ts). */
export interface NativePairing {
  pcs?(): string;
  forgetPc?(id: string): boolean;
}

export interface AccessOptions {
  session: Session;
  kind: ClientKind;
  /** Browser pairing needs the agent's own origin. False for `?agent=` overrides, demo and preview. */
  browserPairing: boolean;
  probe: () => Promise<boolean>;
  native?: NativePairing | null;
}

export interface Access {
  view: Readable<AccessView>;
  /** The browser is paired: connect again. */
  paired(): void;
  stop(): void;
}

/** The PC this phone is currently paired with, or null when the bridge cannot say. */
export function activePc(native: NativePairing | null | undefined): { id: string; name: string } | null {
  if (!native || typeof native.pcs !== 'function') return null;
  try {
    const list = JSON.parse(native.pcs()) as Array<{ id?: unknown; name?: unknown; current?: unknown }>;
    const cur = Array.isArray(list) ? list.find((p) => p && p.current === true && typeof p.id === 'string') : undefined;
    return cur ? { id: cur.id as string, name: typeof cur.name === 'string' ? cur.name : '' } : null;
  } catch {
    return null;
  }
}

export function createAccess(o: AccessOptions): Access {
  const view = writable<AccessView>({ state: 'ok' });
  let probing = false;
  let done = false;

  const offRevoked = o.session.revoked.subscribe((revoked) => {
    if (!revoked || done) return;
    if (o.native) {
      // Ask the shell to drop the pairing so it does not keep reconnecting with a dead token.
      const pc = activePc(o.native);
      if (pc && typeof o.native.forgetPc === 'function') o.native.forgetPc(pc.id);
      view.set({ state: 'removed', pcName: pc && pc.name ? pc.name : null });
    } else if (o.kind === 'browser' && o.browserPairing) {
      view.set({ state: 'pair', reason: 'revoked' });
    }
  });

  const offFailures = o.session.openFailures.subscribe((n) => {
    if (n < 1 || done || probing || o.native || o.kind !== 'browser' || !o.browserPairing) return;
    if (view.get().state !== 'ok') return;
    probing = true;
    void o.probe().then((reachable) => {
      probing = false;
      if (done || !reachable || view.get().state !== 'ok' || o.session.openFailures.get() < 1) return;
      o.session.halt();
      view.set({ state: 'pair', reason: 'unpaired' });
    });
  });

  return {
    view: { subscribe: view.subscribe },
    paired() {
      view.set({ state: 'ok' });
      o.session.restart();
    },
    stop() {
      done = true;
      offRevoked();
      offFailures();
    }
  };
}
