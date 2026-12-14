// The overlays inside the real App: toasts, the page switch card, approval cards above every page, phone care and the battery reminder.
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import App from '../App.svelte';
import { makeDeps, mountInto, preloadWidgets, settled, snap } from '../widgets/harness';
import { answer } from '../widgets/ext-test-kit';

// The overlays are a lazy chunk. Load them first so a test does not race the import.
beforeAll(async () => {
  await preloadWidgets();
  await Promise.all([import('./Overlays.svelte'), import('./ApprovalOverlay.svelte'), import('../widgets/messages.json')]);
}, 60_000);

const layout = {
  grid: { cols: 12, rows: 6 },
  pages: [
    { id: 'home', title: 'Home', home: true, widgets: [{ id: 'clk', type: 'clock', at: [0, 0, 4, 2] }] },
    { id: 'sys', title: 'System', widgets: [{ id: 'note', type: 'note', at: [0, 0, 4, 2], options: { text: 'On the system page' } }] },
    { id: 'far', title: 'Far', widgets: [] }
  ]
};

const cleanups: Array<() => void> = [];
afterEach(() => {
  while (cleanups.length) cleanups.pop()?.();
  document.body.innerHTML = '';
  document.documentElement.removeAttribute('data-theme');
  window.rustydeck = undefined;
});

function fakeBridge() {
  const log: string[] = [];
  const state = { care: '{"mode":"active","black":false,"clock":false}', settings: '{"lockNight":true}' };
  return {
    log,
    state,
    bridge: {
      vibrate: (p: string) => log.push(`vibrate:${p}`),
      wake: () => log.push('wake'),
      setNight: (on: boolean) => log.push(`night:${on}`),
      setPcLocked: (on: boolean) => log.push(`locked:${on}`),
      careState: () => state.care,
      careSettings: () => state.settings
    }
  };
}

async function boot(opts: { preview?: boolean } = {}) {
  const env = makeDeps();
  const fb = fakeBridge();
  (env.deps as { bridge: unknown }).bridge = fb.bridge;
  document.documentElement.setAttribute('data-theme', 'graphite');
  const m = mountInto(App, { session: env.session, deps: env.deps, preview: opts.preview ?? false });
  cleanups.push(m.destroy);
  await settled();
  snap(env.ws, 'layout', layout);
  await settled();
  const text = () => m.target.textContent ?? '';
  const button = (label: string) => [...m.target.querySelectorAll<HTMLButtonElement>('button')].find((b) => b.textContent?.trim() === label);
  return { ...env, ...fb, ...m, text, button };
}

describe('toasts', () => {
  it('shows a new notification, wakes the screen and buzzes, but not the ones already in the ring', async () => {
    const a = await boot();
    snap(a.ws, 'notify', { seq: 1, items: [{ seq: 1, kind: 'notify', data: { title: 'Old news' } }] });
    await settled();
    expect(a.text()).not.toContain('Old news');
    snap(a.ws, 'notify', {
      seq: 2,
      items: [{ seq: 2, kind: 'notify', data: { title: 'Build failed', text: 'main is red', level: 'error', wake: true, vibrate: [200, 100, 200] } }, { seq: 1, kind: 'notify', data: { title: 'Old news' } }]
    });
    await settled();
    expect(a.text()).toContain('Build failed: main is red');
    expect(a.text()).not.toContain('Old news');
    expect(a.target.querySelector('.toast[data-kind="crit"]')).not.toBeNull();
    expect(a.log).toEqual(['wake', 'vibrate:[200,100,200]']);
  });

  it('closes a toast with its button and leaves to a page with Show', async () => {
    const a = await boot();
    snap(a.ws, 'notify', { seq: 1, items: [] });
    await settled();
    snap(a.ws, 'notify', { seq: 2, items: [{ seq: 2, kind: 'notify', data: { title: 'Look', page: 'sys' } }] });
    await settled();
    expect(a.text()).toContain('Look');
    a.button('Show')!.click();
    await settled();
    expect(a.text()).not.toContain('Look');
    expect(a.target.querySelector('.dot.current') === a.target.querySelectorAll('.dot')[1]).toBe(true);
    snap(a.ws, 'notify', { seq: 3, items: [{ seq: 3, kind: 'notify', data: { title: 'Second' } }] });
    await settled();
    a.target.querySelector<HTMLButtonElement>('.toast button[aria-label="Close"]')!.click();
    await settled();
    expect(a.text()).not.toContain('Second');
  });

  it('shows no toast text as markup', async () => {
    const a = await boot();
    snap(a.ws, 'notify', { seq: 1, items: [] });
    await settled();
    snap(a.ws, 'notify', { seq: 2, items: [{ seq: 2, kind: 'notify', data: { title: '<img src=x onerror=alert(1)>' } }] });
    await settled();
    expect(a.target.querySelector('img')).toBeNull();
    expect(a.text()).toContain('<img src=x onerror=alert(1)>');
  });

  it('does nothing in the editor preview', async () => {
    const a = await boot({ preview: true });
    expect(a.ws.sent.some((m) => JSON.stringify(m).includes('"notify"'))).toBe(false);
  });
});

describe('page switches', () => {
  it('shows a card with a countdown and goes now on request', async () => {
    const a = await boot();
    snap(a.ws, 'events', { seq: 1, items: [] });
    await settled();
    snap(a.ws, 'events', { seq: 2, items: [{ seq: 2, kind: 'page', data: { page: 'sys', countdown: 5 } }] });
    await settled();
    expect(a.text()).toContain('Going to System in 5 s');
    a.button('Go now')!.click();
    await settled();
    expect(a.text()).not.toContain('Going to');
    expect(a.target.querySelectorAll('.dot')[1]!.classList.contains('current')).toBe(true);
  });

  it('stays when asked, and goes back to the page shown before', async () => {
    const a = await boot();
    snap(a.ws, 'events', { seq: 1, items: [] });
    await settled();
    snap(a.ws, 'events', { seq: 2, items: [{ seq: 2, kind: 'page', data: { page: 'far', countdown: 5 } }] });
    await settled();
    a.button('Stay')!.click();
    await settled();
    expect(a.text()).not.toContain('Going to');
    expect(a.target.querySelectorAll('.dot')[0]!.classList.contains('current')).toBe(true);
    snap(a.ws, 'events', { seq: 3, items: [{ seq: 3, kind: 'page', data: { page: 'far', countdown: 0 } }] });
    await settled();
    expect(a.target.querySelectorAll('.dot')[2]!.classList.contains('current')).toBe(true);
    snap(a.ws, 'events', { seq: 4, items: [{ seq: 4, kind: 'page', data: { page: 'back', countdown: 0 } }] });
    await settled();
    expect(a.target.querySelectorAll('.dot')[0]!.classList.contains('current')).toBe(true);
  });

  it('ignores a page that does not exist and asks the agent again on refresh', async () => {
    const a = await boot();
    snap(a.ws, 'events', { seq: 1, items: [] });
    await settled();
    snap(a.ws, 'events', { seq: 2, items: [{ seq: 2, kind: 'page', data: { page: 'nope', countdown: 0 } }, { seq: 3, kind: 'refresh', data: null }] });
    await settled();
    expect(a.target.querySelectorAll('.dot')[0]!.classList.contains('current')).toBe(true);
    expect(a.ws.sent.filter((m) => m.t === 'resync').length).toBeGreaterThan(0);
  });
});

describe('phone care', () => {
  it('applies the Black theme while care asks for it, then restores the theme', async () => {
    const a = await boot();
    expect(document.documentElement.getAttribute('data-theme')).toBe('graphite');
    window.rustydeck!.onCare!({ mode: 'night', black: true, clock: false });
    expect(document.documentElement.getAttribute('data-theme')).toBe('black');
    window.rustydeck!.onCare!({ mode: 'active', black: false, clock: false });
    expect(document.documentElement.getAttribute('data-theme')).toBe('graphite');
    a.destroy();
  });

  it('starts black when care already says so, and keeps the other callbacks of the shell', async () => {
    const env = makeDeps();
    const fb = fakeBridge();
    fb.state.care = '{"mode":"night","black":true,"clock":false}';
    (env.deps as { bridge: unknown }).bridge = fb.bridge;
    document.documentElement.setAttribute('data-theme', 'paper');
    const m = mountInto(App, { session: env.session, deps: env.deps });
    cleanups.push(m.destroy);
    await settled();
    expect(document.documentElement.getAttribute('data-theme')).toBe('black');
    expect(typeof window.rustydeck?.onLifecycle).toBe('function');
    expect(typeof window.rustydeck?.onBack).toBe('function');
    window.rustydeck!.onCare!({ mode: 'active', black: false, clock: false });
    expect(document.documentElement.getAttribute('data-theme')).toBe('paper');
  });

  it('shows the battery reminder as a toast', async () => {
    const a = await boot();
    window.rustydeck!.onBatteryCare!();
    flushSync();
    await settled();
    expect(a.text()).toContain('The phone has been full for a while.');
  });

  it('forwards the PC lock state to the phone', async () => {
    const a = await boot();
    snap(a.ws, 'pc.locked', { locked: true });
    expect(a.log).toContain('locked:true');
    snap(a.ws, 'pc.locked', { locked: false });
    expect(a.log.filter((l) => l.startsWith('locked:'))).toEqual(['locked:true', 'locked:false']);
  });

  it('applies the night event a rule sends', async () => {
    const a = await boot();
    snap(a.ws, 'events', { seq: 1, items: [] });
    await settled();
    snap(a.ws, 'events', { seq: 2, items: [{ seq: 2, kind: 'night', data: { on: true } }] });
    expect(a.log).toContain('night:true');
  });
});

describe('approval cards above the pages', () => {
  const req = { id: 'ap1', plugin: 'ai-claude-code', tool: 'Bash', title: 'Run npm test', risk: 'normal', createdAt: 1, expiresAt: 61_000 };

  it('appear on any page, light the screen once, and answer', async () => {
    const a = await boot();
    snap(a.ws, 'approvals', { seq: 1, pending: [req] });
    await settled();
    await settled();
    expect(a.target.querySelector('[role="region"]')?.textContent).toContain('Run npm test');
    expect(a.log.filter((l) => l === 'wake')).toHaveLength(1);
    expect(a.log).toContain('vibrate:[120,80,120]');
    snap(a.ws, 'approvals', { seq: 2, pending: [req] });
    await settled();
    expect(a.log.filter((l) => l === 'wake')).toHaveLength(1);
    a.button('Allow')!.click();
    flushSync();
    expect(a.ws.last('act')).toMatchObject({ action: 'approval.answer', args: { id: 'ap1', decision: 'allow' } });
    answer(a.ws, { ok: true });
    snap(a.ws, 'approvals', { seq: 3, pending: [] });
    await settled();
    expect(a.target.querySelector('[role="region"]')).toBeNull();
  });

  it('require a hold for a high-risk request', async () => {
    const a = await boot();
    snap(a.ws, 'approvals', { seq: 1, pending: [{ ...req, id: 'ap9', risk: 'high', holdRequired: true, title: 'Delete files' }] });
    await settled();
    await settled();
    expect(a.button('Allow')).toBeUndefined();
    expect(a.button('Hold to allow')).toBeDefined();
  });

  it('are not asked for in the editor preview', async () => {
    const a = await boot({ preview: true });
    snap(a.ws, 'approvals', { seq: 1, pending: [req] });
    await settled();
    expect(a.target.querySelector('[role="region"]')).toBeNull();
  });
});

describe('bridge in a browser', () => {
  it('works without any bridge', async () => {
    const env = makeDeps();
    const m = mountInto(App, { session: env.session, deps: env.deps });
    cleanups.push(m.destroy);
    await settled();
    snap(env.ws, 'layout', layout);
    snap(env.ws, 'notify', { seq: 1, items: [] });
    snap(env.ws, 'notify', { seq: 2, items: [{ seq: 2, kind: 'notify', data: { title: 'Hi', wake: true, vibrate: 'short' } }] });
    await settled();
    expect(m.target.textContent).toContain('Hi');
    expect(vi.isFakeTimers()).toBe(false);
  });
});


