// A change of clock, unit or language redraws the widgets that format values, but never resets a running timer or Pomodoro.
import { flushSync } from 'svelte';
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { writable } from '@rustydeck/sdk';
import WidgetHost from './WidgetHost.svelte';
import { makeDeps, mountInto, preloadWidgets, settled } from './harness';
import { cfg, cleanAll, cleanups } from './ext-test-kit';
import { EMPTY_APPEARANCE, type AppearanceController, type AppearanceState } from '../shell/appearance';

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

function controller() {
  let prefs: ReturnType<AppearanceController['prefs']> = { hour12: undefined, tempUnit: 'C', language: undefined };
  const base: AppearanceState = { ap: EMPTY_APPEARANCE, pub: {}, careBlack: false, loaded: { appearance: true, pub: true } };
  const state = writable<AppearanceState>(base);
  const ctl: AppearanceController = { state, style: () => '', contrast: () => null, surface: () => 'card', setCareBlack: () => undefined, prefs: () => prefs, stop: () => undefined };
  return {
    ctl,
    change(p: Partial<typeof prefs>) {
      prefs = { ...prefs, ...p };
      state.set({ ...base, pub: { clock24h: p.hour12 === undefined ? undefined : !p.hour12 } });
      flushSync();
    }
  };
}

async function mountWith(type: string, options: Record<string, unknown> = {}) {
  const env = makeDeps();
  const c = controller();
  env.deps.appearance = c.ctl;
  const m = mountInto(WidgetHost, { cfg: cfg(type, options), deps: env.deps, cellPx: 64, orientation: 'landscape', offline: false });
  cleanups.push(m.destroy);
  await settled();
  return { ...c, ...m, q: <T extends Element = HTMLElement>(s: string) => m.target.querySelector<T>(s), buttons: () => [...m.target.querySelectorAll('button')] };
}

describe('settings changes and running state', () => {
  it('keep a running timer running', async () => {
    const w = await mountWith('timer', { presets: '2' });
    const timer = w.q('[role="timer"]')!;
    w.buttons().find((b) => b.textContent === 'Start')!.click();
    flushSync();
    expect(w.buttons().some((b) => b.textContent === 'Pause')).toBe(true);
    w.change({ hour12: false });
    await settled();
    w.change({ tempUnit: 'F' });
    await settled();
    w.change({ language: 'de' });
    await settled();
    // Same element, still counting: Pause is still offered and Start is not.
    expect(w.q('[role="timer"]')).toBe(timer);
    expect(w.buttons().some((b) => b.textContent === 'Pause')).toBe(true);
    expect(w.buttons().some((b) => b.textContent === 'Start')).toBe(false);
  });

  it('keep a running Pomodoro running', async () => {
    const w = await mountWith('pomodoro');
    const timer = w.q('[role="timer"]')!;
    w.buttons().find((b) => b.textContent === 'Start')!.click();
    flushSync();
    w.change({ hour12: true });
    await settled();
    expect(w.q('[role="timer"]')).toBe(timer);
    expect(w.buttons().some((b) => b.textContent === 'Pause')).toBe(true);
  });

  it('keep a timer running inside a stack', async () => {
    const w = await mountWith('stack', { items: [{ type: 'timer', options: { presets: '3' } }, { type: 'clock' }] });
    const timer = w.q('[role="timer"]')!;
    expect(timer).not.toBeNull();
    w.buttons().find((b) => b.textContent === 'Start')!.click();
    flushSync();
    w.change({ hour12: false });
    await settled();
    expect(w.q('[role="timer"]')).toBe(timer);
    expect(w.buttons().some((b) => b.textContent === 'Pause')).toBe(true);
  });

  it('still redraw a widget that formats values', async () => {
    const w = await mountWith('clock');
    const before = w.q('.body > *')!;
    expect(before).not.toBeNull();
    w.change({ hour12: false });
    await settled();
    const after = w.q('.body > *')!;
    expect(after).not.toBeNull();
    expect(after).not.toBe(before);
  });
});
