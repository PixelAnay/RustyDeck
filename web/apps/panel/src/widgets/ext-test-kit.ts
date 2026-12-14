// Shared helpers of the tests of the M6 to M10 widgets: mount one widget through the real WidgetHost on a fake socket.
import { flushSync } from 'svelte';
import WidgetHost from './WidgetHost.svelte';
import { makeDeps, mountInto, settled } from './harness';
import type { WidgetCfg } from '../store/layout';

export const cleanups: Array<() => void> = [];

export function cleanAll(): void {
  while (cleanups.length) cleanups.pop()?.();
  document.body.innerHTML = '';
}

export function cfg(type: string, options: Record<string, unknown> = {}, at = { x: 0, y: 0, w: 6, h: 4 }): WidgetCfg {
  return { id: `${type}-1`, type, at, show: 'both', options };
}

export async function show(c: WidgetCfg, offline = false) {
  const env = makeDeps();
  const m = mountInto(WidgetHost, { cfg: c, deps: env.deps, cellPx: 64, orientation: 'landscape', offline });
  cleanups.push(m.destroy);
  await settled();
  return {
    ...env,
    ...m,
    state: () => m.target.querySelector('[data-state]')?.getAttribute('data-state') ?? '',
    text: () => m.target.textContent ?? '',
    q: <T extends Element = HTMLElement>(sel: string) => m.target.querySelector<T>(sel),
    all: <T extends Element = HTMLElement>(sel: string) => [...m.target.querySelectorAll<T>(sel)]
  };
}

/** Answers the last `act` the widget sent. */
export function answer(ws: { last(t: string): Record<string, unknown> | undefined; push(m: object): void }, res: { ok: boolean; data?: unknown; error?: { code: string; message: string } }): void {
  const sent = ws.last('act') as { req: number };
  ws.push({ t: 'res', req: sent.req, ...res });
}

export function type(input: HTMLInputElement, value: string, event = 'change'): void {
  input.value = value;
  input.dispatchEvent(new Event(event, { bubbles: true }));
  flushSync();
}

export { flushSync };
