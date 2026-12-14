import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import WidgetHost from './WidgetHost.svelte';
import { registry } from './registry';
import { gone, makeDeps, mountInto, preloadWidgets, settled, snap } from './harness';

beforeAll(preloadWidgets, 60_000);
import type { WidgetCfg } from '../store/layout';

const cleanups: Array<() => void> = [];
afterEach(() => {
  while (cleanups.length) cleanups.pop()?.();
  document.body.innerHTML = '';
});

function cfg(type: string, options: Record<string, unknown> = {}, at = { x: 0, y: 0, w: 4, h: 3 }): WidgetCfg {
  return { id: `${type}-1`, type, at, show: 'both', options };
}

async function show(c: WidgetCfg, offline = false) {
  const env = makeDeps();
  const m = mountInto(WidgetHost, { cfg: c, deps: env.deps, cellPx: 64, orientation: 'landscape', offline });
  cleanups.push(m.destroy);
  await settled();
  return { ...env, ...m, state: () => m.target.querySelector('[data-state]')?.getAttribute('data-state') ?? '', text: () => m.target.textContent ?? '' };
}

// Topic-driven widgets: [type, options, topic, a live payload, a text that must show in the live state].
const TOPIC_WIDGETS: Array<[string, Record<string, unknown>, string, unknown, RegExp]> = [
  ['metric', { metric: 'sys.cpu.usage' }, 'sys.cpu', { usage: 47.2, history: [1, 2, 3] }, /47\s*%/],
  ['metric', { metric: 'sys.cpu.usage', style: 'gauge' }, 'sys.cpu', { usage: 47.2 }, /47\s*%/],
  ['metric', { metric: 'sys.cpu.usage', style: 'chart' }, 'sys.cpu', { usage: 47.2, history: [10, 20, 30] }, /47\s*%/],
  ['now-playing', {}, 'media.now', { title: 'Sample track', artist: 'Sample artist', playing: true }, /Sample track/],
  ['volume', {}, 'audio.master', { volume: 42, muted: false }, /42/],
  ['inbox', {}, 'inbox', { items: [{ id: 'a', title: 'Build finished', level: 'ok', at: 1_699_999_940_000 }] }, /Build finished/],
  ['weather', {}, 'weather.now', { tempC: 18.4, condition: 'rain', place: 'Sample city' }, /18\s*°C/],
  ['value', { key: 'build', unit: 's' }, 'push.build', { value: 41.5 }, /41\.5/],
  ['net', { topic: 'sys.net' }, 'sys.net', { rxBps: 3_200_000, txBps: 200_000, rxHistory: [1, 2] }, /3\.2\s*MB\/s/]
];

describe.each(TOPIC_WIDGETS)('%s %j', (type, options, topic, payload, liveText) => {
  it('shows "Waiting for data" before the first value', async () => {
    const w = await show(cfg(type, options));
    expect(w.state()).toBe('loading');
    expect(w.text()).toContain('Waiting for data');
  });

  it('renders the live value', async () => {
    const w = await show(cfg(type, options));
    snap(w.ws, topic, payload);
    await settled();
    expect(w.state()).toBe('live');
    expect(w.text()).toMatch(liveText);
  });

  it('says plainly when the computer does not report it', async () => {
    const w = await show(cfg(type, options));
    gone(w.ws, topic, 'not_supported');
    await settled();
    expect(w.state()).toBe('unavailable');
    expect(w.text()).toContain('is not reported by this computer.');
  });

  it('names a permission problem', async () => {
    const w = await show(cfg(type, options));
    gone(w.ws, topic, 'permission');
    await settled();
    expect(w.state()).toBe('unavailable');
    expect(w.text()).toContain('not allowed to read');
  });

  it('shows an error with a way forward and announces it', async () => {
    const w = await show(cfg(type, options));
    gone(w.ws, topic, 'error');
    await settled();
    expect(w.state()).toBe('error');
    expect(w.text()).toContain('will try again');
    expect(w.target.querySelector('[role="alert"]')).not.toBeNull();
  });

  it('shows needs setup with an action that opens setup for this widget', async () => {
    const w = await show(cfg(type, options));
    gone(w.ws, topic, 'needs_setup');
    await settled();
    expect(w.state()).toBe('needs-setup');
    const btn = w.target.querySelector<HTMLButtonElement>('button.act');
    expect(btn?.textContent).toBe('Open setup');
    btn?.click();
    expect(w.openSetup).toHaveBeenCalledWith(`widget:${type}-1`);
  });

  it('keeps the last value and shows its age when the provider serves cached data', async () => {
    const w = await show(cfg(type, options));
    snap(w.ws, topic, { ...(payload as object), stale: true, asOf: 1_700_000_000_000 - 120_000 });
    await settled();
    expect(w.state()).toBe('stale');
    expect(w.text()).toContain('2 min ago');
    expect(w.text()).toMatch(liveText);
  });

  it('dims the values, not the whole widget, while the PC is offline', async () => {
    const w = await show(cfg(type, options), true);
    snap(w.ws, topic, payload);
    await settled();
    expect(w.state()).toBe('live');
    expect(w.target.querySelector('[data-offline="true"]')).not.toBeNull();
    expect(w.text()).toMatch(liveText);
  });
});

describe('widgets that need setup before they have a topic', () => {
  it.each([
    ['metric', {}, 'Choose which value to show.'],
    ['value', {}, 'Choose the key this widget reads.'],
    ['note', {}, 'Write the note text.'],
    ['title', {}, 'Write the title text.'],
    ['action-grid', {}, 'Add at least one action.']
  ])('%s without options', async (type, options, message) => {
    const w = await show(cfg(type, options));
    expect(w.state()).toBe('needs-setup');
    expect(w.text()).toContain(message);
    expect(w.target.querySelector('button.act')).not.toBeNull();
  });
});

describe('widgets that need no topic', () => {
  it('clock shows the time and the date', async () => {
    const w = await show(cfg('clock', { seconds: true }));
    expect(w.state()).toBe('live');
    expect(w.target.querySelector('.clock')?.textContent).toMatch(/\d{1,2}:\d{2}:\d{2}/);
    expect(w.target.querySelector('.w-label')?.textContent?.length).toBeGreaterThan(3);
  });

  it('clock wakes on the next whole second, not on a fixed interval', async () => {
    vi.useFakeTimers();
    try {
      vi.setSystemTime(new Date(2026, 0, 1, 10, 0, 0, 400));
      const env = makeDeps();
      const m = mountInto(WidgetHost, { cfg: cfg('clock', { seconds: true }), deps: env.deps, cellPx: 64, orientation: 'landscape', offline: false });
      cleanups.push(m.destroy);
      for (let i = 0; i < 10; i++) await vi.advanceTimersByTimeAsync(0);
      expect(m.target.querySelector('.clock')?.textContent).toMatch(/10:00:00/);
      await vi.advanceTimersByTimeAsync(700);
      flushSync();
      expect(m.target.querySelector('.clock')?.textContent).toMatch(/10:00:01/);
    } finally {
      vi.useRealTimers();
    }
  });

  it('title and note show their text as text, not markup', async () => {
    const t = await show(cfg('title', { text: '<b>Desk</b>' }));
    expect(t.target.querySelector('h2')?.textContent).toBe('<b>Desk</b>');
    expect(t.target.querySelector('b')).toBeNull();
    const n = await show(cfg('note', { text: '<img src=x onerror=alert(1)>' }));
    expect(n.target.querySelector('img')).toBeNull();
  });

  it('meters show a row per item and "No data" for a missing value, never zero', async () => {
    const w = await show(cfg('meters', {}));
    expect(w.state()).toBe('live');
    expect(w.text()).toContain('CPU');
    expect(w.text()).toContain('Memory');
    expect(w.text()).toContain('No data');
    snap(w.ws, 'sys.cpu', { usage: 12.4 });
    await settled();
    expect(w.text()).toMatch(/12\s*%/);
    expect(w.text()).toContain('No data');
  });

  it('action-grid runs the action with its arguments and shows the failure in words', async () => {
    const w = await show(cfg('action-grid', { actions: [{ id: 'shortcut.run', label: 'Mute mic', args: { id: 'mic' } }] }));
    const btn = w.target.querySelector<HTMLButtonElement>('button.btn')!;
    expect(btn.textContent).toBe('Mute mic');
    btn.click();
    flushSync();
    const sent = w.ws.last('act')!;
    expect(sent.action).toBe('shortcut.run');
    expect(sent.args).toEqual({ id: 'mic' });
    expect(btn.getAttribute('aria-busy')).toBe('true');
    w.ws.push({ t: 'res', req: sent.req, ok: false, error: { code: 'not_available', message: 'No microphone found.' } });
    await settled();
    expect(w.text()).toContain('Mute mic did not run: No microphone found.');
    expect(btn.getAttribute('aria-busy')).toBe('false');
  });

  it('volume sends the final slider value and the mute toggle', async () => {
    const w = await show(cfg('volume', {}));
    snap(w.ws, 'audio.master', { volume: 30, muted: false });
    await settled();
    const slider = w.target.querySelector<HTMLInputElement>('input[type="range"]')!;
    expect(slider.getAttribute('aria-label')).toBe('Volume');
    slider.value = '55';
    slider.dispatchEvent(new Event('change', { bubbles: true }));
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'audio.master.set', args: { value: 55 } });
    w.target.querySelector<HTMLButtonElement>('button[aria-label="Mute"]')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'audio.master.mute', args: { value: true } });
  });

  it('now playing toggles its label and sends playPause', async () => {
    const w = await show(cfg('now-playing', {}));
    snap(w.ws, 'media.now', { title: 'Sample track', playing: true, positionMs: 50, durationMs: 100 });
    await settled();
    const pause = w.target.querySelector<HTMLButtonElement>('button[aria-label="Pause"]')!;
    expect(pause.getAttribute('aria-pressed')).toBe('true');
    pause.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'media.playPause' });
    snap(w.ws, 'media.now', { title: 'Sample track', playing: false });
    await settled();
    expect(w.target.querySelector('button[aria-label="Play"]')).not.toBeNull();
  });

  it('now playing says so when nothing is playing', async () => {
    const w = await show(cfg('now-playing', {}));
    snap(w.ws, 'media.now', {});
    await settled();
    expect(w.state()).toBe('live');
    expect(w.text()).toContain('Nothing is playing.');
  });

  it('inbox says when it is empty and counts what does not fit', async () => {
    const w = await show(cfg('inbox', {}, { x: 0, y: 0, w: 4, h: 1 }));
    snap(w.ws, 'inbox', { items: [] });
    await settled();
    expect(w.text()).toContain('No notifications yet.');
    snap(w.ws, 'inbox', { items: [{ id: '1', title: 'One', at: 3 }, { id: '2', title: 'Two', at: 2 }, { id: '3', title: 'Three', at: 1 }] });
    await settled();
    expect(w.text()).toContain('One');
    expect(w.text()).toContain('2 more');
  });

  it('metric shows a threshold word, not only a color, and "No data" for a missing field', async () => {
    const w = await show(cfg('metric', { metric: 'sys.cpu.usage', warnAt: 70, critAt: 90 }));
    snap(w.ws, 'sys.cpu', { usage: 95 });
    await settled();
    expect(w.text()).toContain('Critical');
    snap(w.ws, 'sys.cpu', { other: 1 });
    await settled();
    expect(w.text()).toContain('No data');
    expect(w.text()).not.toMatch(/\b0\s*%/);
  });

  it('weather converts to Fahrenheit on request', async () => {
    const w = await show(cfg('weather', { units: 'F' }));
    snap(w.ws, 'weather.now', { tempC: 20, condition: 'clear' });
    await settled();
    expect(w.text()).toMatch(/68\s*°F/);
  });

  it('an unknown widget type explains itself instead of showing a blank box', async () => {
    const w = await show(cfg('hologram'));
    expect(w.state()).toBe('unavailable');
    expect(w.text()).toContain('does not know the widget type "hologram"');
  });
});

describe('subscriptions follow the mounted widgets', () => {
  it('subscribes on mount and releases after the grace period', async () => {
    vi.useFakeTimers();
    try {
      const env = makeDeps();
      const m = mountInto(WidgetHost, { cfg: cfg('metric', { metric: 'sys.cpu.usage' }), deps: env.deps, cellPx: 64, orientation: 'landscape', offline: false });
      for (let i = 0; i < 10; i++) await vi.advanceTimersByTimeAsync(0);
      expect(env.ws.last('sub')).toEqual({ t: 'sub', topics: [{ topic: 'sys.cpu', every: 1000 }] });
      m.destroy();
      await vi.advanceTimersByTimeAsync(10_001);
      expect(env.ws.last('unsub')).toEqual({ t: 'unsub', topics: ['sys.cpu'] });
    } finally {
      vi.useRealTimers();
    }
  });
});

describe('registry', () => {
  it('has every P0 widget type from the blueprint', () => {
    for (const t of ['clock', 'metric', 'meters', 'now-playing', 'volume', 'action-grid', 'note', 'value', 'inbox', 'title', 'weather']) {
      expect(registry.has(t), t).toBe(true);
    }
  });
});
describe('action-grid title', () => {
  it('keeps the title from shrinking under the buttons, and lets the buttons scroll instead of overflow', async () => {
    // The .w-label flex-shrink rule lives in widgets.css (CSS is not applied under happy-dom); pnpm shots asserts the real geometry.
    const svelte = (await import('./ActionGrid.svelte?raw')).default;
    expect(svelte).toMatch(/\.actions\s*\{[^}]*min-height:\s*0[^}]*overflow-y:\s*auto/);
    const w = await show(cfg('action-grid', { label: 'Media', actions: [{ id: 'media.prev', label: 'Previous' }] }, { x: 0, y: 0, w: 4, h: 2 }));
    expect(w.target.querySelector('.w-label')?.textContent).toBe('Media');
  });
});
