// Test harness: a real Session on a fake socket, real i18n and formatters, and a mounted component.
import { flushSync, mount, unmount, type Component } from 'svelte';
import { vi } from 'vitest';
import { createFormatters } from '@rustydeck/sdk';
import { createPanelI18n } from '../i18n';
import { Session } from '../store/session';
import { fakeTransport, type FakeSocket } from '../store/fake';
import type { PanelDeps } from './context';

/** Loads every widget chunk once, so later mounts resolve from the module cache and tests do not race the import. */
export async function preloadWidgets(): Promise<void> {
  const { registry } = await import('./registry');
  await Promise.all([...registry.values()].map((d) => d.load()));
}

export function makeDeps(nowMs = 1_700_000_000_000): { deps: PanelDeps; session: Session; ws: FakeSocket; openSetup: ReturnType<typeof vi.fn> } {
  const { transport, sockets } = fakeTransport();
  const session = new Session({ transport, now: () => nowMs, actTimeoutMs: 50 });
  session.start();
  const ws = sockets[0] as FakeSocket;
  ws.open();
  const i18n = createPanelI18n();
  const openSetup = vi.fn();
  const deps: PanelDeps = { session, i18n, fmt: createFormatters('en-US', i18n.t, () => nowMs), bridge: null, openSetup, attention: vi.fn() };
  return { deps, session, ws, openSetup };
}

let seq = 0;
/** Pushes a full value for a topic, as the agent would after a subscribe. */
export function snap(ws: FakeSocket, topic: string, data: unknown): void {
  ws.push({ t: 'snap', topic, rev: ++seq, data });
  flushSync();
}

export function gone(ws: FakeSocket, topic: string, reason: string): void {
  ws.push({ t: 'gone', topic, reason });
  flushSync();
}

// any: tests mount components with different prop types through one helper.
// eslint-disable-next-line @typescript-eslint/no-explicit-any
export function mountInto(component: Component<any>, props: Record<string, unknown>): { target: HTMLElement; destroy: () => void } {
  const target = document.createElement('div');
  document.body.appendChild(target);
  const instance = mount(component, { target, props });
  flushSync();
  return {
    target,
    destroy: () => {
      unmount(instance);
      target.remove();
    }
  };
}

/** Waits until the lazy widget chunk has loaded and rendered. */
export async function settled(): Promise<void> {
  // Wait for lazy chunks and effects: at least 4 turns, then until the DOM stops changing (max 40 turns).
  let stable = 0;
  let last = '';
  for (let i = 0; i < 40 && (i < 4 || stable < 3); i++) {
    await Promise.resolve();
    await new Promise((r) => setTimeout(r, 0));
    flushSync();
    const now = document.body.innerHTML;
    stable = now === last ? stable + 1 : 0;
    last = now;
  }
}