import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import App from '../App.svelte';
import { makeDeps, mountInto, preloadWidgets, settled, snap } from '../widgets/harness';

beforeAll(preloadWidgets, 60_000);

const layout = {
  grid: { cols: 12, rows: 6 },
  idleReturnSec: 20,
  pages: [
    { id: 'home', title: 'Home', home: true, widgets: [{ id: 'clk', type: 'clock', at: [0, 0, 4, 2] }] },
    { id: 'sys', title: 'System', widgets: [{ id: 'note', type: 'note', at: [0, 0, 4, 2], options: { text: 'On the system page' } }] },
    { id: 'far', title: 'Far', widgets: [{ id: 'title', type: 'title', at: [0, 0, 4, 2], options: { text: 'Far away' } }] },
    { id: 'empty', title: 'Empty', widgets: [] }
  ]
};

/** A pointer event with the fields the swipe code reads. happy-dom has no PointerEvent constructor we can rely on. */
function pointer(el: Element, type: string, id: number, x: number, t: number): void {
  const e = new Event(type, { bubbles: true });
  Object.defineProperties(e, { pointerId: { value: id }, pointerType: { value: 'touch' }, clientX: { value: x }, clientY: { value: 100 }, button: { value: 0 }, timeStamp: { value: t } });
  el.dispatchEvent(e);
}

const cleanups: Array<() => void> = [];
afterEach(() => {
  while (cleanups.length) cleanups.pop()?.();
  document.body.innerHTML = '';
});

async function boot(opts: { sendLayout?: boolean; demo?: boolean } = {}) {
  const env = makeDeps();
  const m = mountInto(App, { session: env.session, deps: env.deps, demo: opts.demo ?? false });
  cleanups.push(m.destroy);
  await settled();
  if (opts.sendLayout !== false) {
    snap(env.ws, 'layout', layout);
    await settled();
  }
  const text = () => m.target.textContent ?? '';
  const dots = () => m.target.querySelector<HTMLButtonElement>('button.dots');
  const dialog = () => m.target.querySelector('[role="dialog"]');
  return { ...env, ...m, text, dots, dialog };
}

describe('App shell', () => {
  it('asks for the layout, and says what it waits for', async () => {
    const a = await boot({ sendLayout: false });
    expect(a.ws.sent.some((m) => m.t === 'sub' && JSON.stringify(m.topics).includes('layout'))).toBe(true);
    expect(a.text()).toContain('Waiting for the layout');
  });

  it('explains an unreadable layout', async () => {
    const a = await boot({ sendLayout: false });
    a.ws.push({ t: 'gone', topic: 'layout', reason: 'error' });
    await settled();
    expect(a.text()).toContain('The layout could not be read');
  });

  it('says so when there are no pages', async () => {
    const a = await boot({ sendLayout: false });
    snap(a.ws, 'layout', { pages: [] });
    await settled();
    expect(a.text()).toContain('There are no pages yet.');
  });

  it('opens on the home page and mounts only the current page and its neighbors', async () => {
    const a = await boot();
    expect(a.target.querySelectorAll('.page')).toHaveLength(4);
    expect(a.target.querySelector('.page.current')?.textContent).toContain('');
    // Page 0 (current) and page 1 (neighbor) have widgets; pages 2 and 3 are empty shells.
    expect(a.text()).toContain('On the system page');
    expect(a.text()).not.toContain('Far away');
  });

  it('shows one dot strip button that opens the overview, and Escape closes it', async () => {
    const a = await boot();
    expect(a.dots()?.getAttribute('aria-label')).toBe('Pages. Open the page overview');
    expect(a.dots()?.querySelectorAll('.dot')).toHaveLength(4);
    expect(a.dots()?.querySelectorAll('.dot.current')).toHaveLength(1);
    a.dots()!.click();
    flushSync();
    expect(a.dialog()).not.toBeNull();
    expect(a.dialog()?.getAttribute('aria-modal')).toBe('true');
    expect(a.dialog()?.textContent).toContain('1 widget');
    const current = a.target.querySelector('[aria-current="page"]');
    expect(current?.textContent).toContain('Home');
    expect(current?.textContent).toContain('Current page');
    a.dialog()!.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    flushSync();
    expect(a.dialog()).toBeNull();
  });

  it('picks a page from the overview, closes it, and loads that page', async () => {
    const a = await boot();
    a.dots()!.click();
    flushSync();
    const cards = [...a.target.querySelectorAll<HTMLButtonElement>('.card')];
    expect(cards.map((c) => c.querySelector('.name')?.textContent)).toEqual(['Home', 'System', 'Far', 'Empty']);
    cards[2]!.click();
    await settled();
    expect(a.dialog()).toBeNull();
    expect(a.target.querySelectorAll('.dot')[2]?.classList.contains('current')).toBe(true);
    expect(a.text()).toContain('Far away');
  });

  it('swipes to the next page with a left drag and ignores a short one', async () => {
    const a = await boot();
    const vp = a.target.querySelector<HTMLElement>('.viewport')!;
    const ptr = (type: string, x: number, t: number) => pointer(vp, type, 1, x, t);
    ptr('pointerdown', 300, 0);
    ptr('pointermove', 295, 20);
    ptr('pointerup', 295, 40);
    flushSync();
    expect(a.target.querySelectorAll('.dot')[0]?.classList.contains('current')).toBe(true);
    ptr('pointerdown', 300, 100);
    ptr('pointermove', 150, 120);
    ptr('pointerup', 150, 140);
    flushSync();
    expect(a.target.querySelectorAll('.dot')[1]?.classList.contains('current')).toBe(true);
  });

  it('keeps a slider drag from turning into a swipe', async () => {
    const a = await boot();
    const vp = a.target.querySelector<HTMLElement>('.viewport')!;
    const slider = document.createElement('input');
    slider.type = 'range';
    vp.querySelector('.page')!.appendChild(slider);
    const ptr = (el: Element, type: string, x: number, t: number) => pointer(el, type, 2, x, t);
    ptr(slider, 'pointerdown', 300, 0);
    ptr(slider, 'pointermove', 100, 20);
    ptr(slider, 'pointerup', 100, 40);
    flushSync();
    expect(a.target.querySelectorAll('.dot')[0]?.classList.contains('current')).toBe(true);
  });

  it('arrow keys change pages', async () => {
    const a = await boot();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(a.target.querySelectorAll('.dot')[1]?.classList.contains('current')).toBe(true);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowLeft', bubbles: true }));
    flushSync();
    expect(a.target.querySelectorAll('.dot')[0]?.classList.contains('current')).toBe(true);
  });

  it('keeps the user on their page when the layout changes', async () => {
    const a = await boot();
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    snap(a.ws, 'layout', { ...layout, pages: [{ id: 'new', title: 'New', widgets: [] }, ...layout.pages] });
    await settled();
    expect(a.target.querySelectorAll('.dot')).toHaveLength(5);
    expect(a.target.querySelectorAll('.dot')[2]?.classList.contains('current')).toBe(true);
  });

  it('shows an empty page in words', async () => {
    const a = await boot();
    a.dots()!.click();
    flushSync();
    [...a.target.querySelectorAll<HTMLButtonElement>('.card')][3]!.click();
    await settled();
    expect(a.text()).toContain('This page is empty.');
  });

  it('labels demo data', async () => {
    const a = await boot({ demo: true });
    expect(a.target.querySelector('.demo')?.textContent).toBe('Demo data');
    expect((await boot({ demo: false })).target.querySelector('.demo')).toBeNull();
  });
});

describe('offline banner and stale marking', () => {
  it('shows one banner when the PC drops, with the time of the last values, and hides it on reconnect', async () => {
    const a = await boot();
    expect(a.target.querySelector('.banner')).toBeNull();
    a.ws.close();
    await settled();
    const banner = a.target.querySelector('.banner');
    expect(banner?.getAttribute('role')).toBe('status');
    expect(banner?.textContent).toMatch(/PC not connected\. Showing values from \d{1,2}:\d{2}/);
    expect(a.target.querySelectorAll('.banner')).toHaveLength(1);
    // Widgets stay on screen with muted values and no per-widget banner.
    expect(a.target.querySelector('[data-offline="true"]')).not.toBeNull();
    expect(a.text()).toContain('On the system page');
  });

  it('says what to check when the PC was never reached', async () => {
    const a = await boot({ sendLayout: false });
    a.ws.close();
    await settled();
    expect(a.target.querySelector('.banner')?.textContent).toContain('Check that RustyDeck is running on your computer.');
  });
});

describe('idle return', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('goes back to the home page after the idle time and not before', async () => {
    const env = makeDeps();
    const m = mountInto(App, { session: env.session, deps: env.deps });
    cleanups.push(m.destroy);
    await vi.advanceTimersByTimeAsync(10);
    snap(env.ws, 'layout', layout);
    await vi.advanceTimersByTimeAsync(50);
    window.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
    flushSync();
    expect(m.target.querySelectorAll('.dot')[1]?.classList.contains('current')).toBe(true);
    await vi.advanceTimersByTimeAsync(19_000);
    expect(m.target.querySelectorAll('.dot')[1]?.classList.contains('current')).toBe(true);
    await vi.advanceTimersByTimeAsync(1_500);
    flushSync();
    expect(m.target.querySelectorAll('.dot')[0]?.classList.contains('current')).toBe(true);
  });
});
describe('App shell: hidden pages and honest offline state', () => {
  it('shows no dot, overview entry or swipe target for a hidden page', async () => {
    const a = await boot({ sendLayout: false });
    snap(a.ws, 'layout', { ...layout, pages: [layout.pages[0], { ...layout.pages[1], hidden: true }, layout.pages[2]] });
    await settled();
    expect(a.dots()?.querySelectorAll('.dot').length).toBe(2);
    a.dots()!.click();
    flushSync();
    await settled();
    const text = a.dialog()?.textContent ?? '';
    expect(text).toContain('Home');
    expect(text).toContain('Far');
    expect(text).not.toContain('System');
  });
  it('says the PC is not connected, not "no layout yet", when the agent never answered', async () => {
    const a = await boot({ sendLayout: false });
    a.ws.close();
    await settled();
    expect(a.text()).toContain('PC not connected');
    expect(a.text()).toContain('Waiting for your PC');
    expect(a.text()).not.toContain('No layout yet');
    expect(a.text()).not.toContain('Demo data');
  });
  it('labels demo mode visibly and only then', async () => {
    const off = await boot({ demo: false });
    expect(off.text()).not.toContain('Demo data');
    const on = await boot({ demo: true });
    expect(on.target.querySelector('.demo')?.textContent).toBe('Demo data');
  });
});

describe('App shell in the editor preview', () => {
  it('boots on the editor postMessage protocol and shows the one page it is sent, even a hidden one', async () => {
    const { previewTransport, PREVIEW_MESSAGE } = await import('../transport/preview');
    const { fakeTransport } = await import('../store/fake');
    const { Session } = await import('../store/session');
    const { createPanelI18n } = await import('../i18n');
    const { createFormatters } = await import('@rustydeck/sdk');
    const { transport, sockets } = fakeTransport();
    const session = new Session({ transport: previewTransport(transport, window) });
    const i18n = createPanelI18n();
    const deps = { session, i18n, fmt: createFormatters('en-US', i18n.t), bridge: null, openSetup: () => {}, attention: () => {} };
    const m = mountInto(App, { session, deps, demo: false, preview: true });
    cleanups.push(m.destroy, () => session.stop());
    session.start();
    sockets[0]!.open();
    await settled();
    expect(m.target.textContent).toContain('Waiting for the layout');
    const draft = { grid: { cols: 12, rows: 6 }, pages: [{ id: 'draft', title: 'Draft', hidden: true, widgets: [{ id: 'n', type: 'note', at: [0, 0, 4, 2], options: { text: 'Edited in the editor' } }] }] };
    window.dispatchEvent(new MessageEvent('message', { data: { type: PREVIEW_MESSAGE, layout: draft }, origin: window.location.origin }));
    flushSync();
    await settled();
    expect(m.target.textContent).toContain('Edited in the editor');
    // A second edit replaces the page.
    window.dispatchEvent(new MessageEvent('message', { data: { type: PREVIEW_MESSAGE, layout: { ...draft, pages: [{ ...draft.pages[0], widgets: [{ id: 'n', type: 'note', at: [0, 0, 4, 2], options: { text: 'Second edit' } }] }] } }, origin: window.location.origin }));
    flushSync();
    await settled();
    expect(m.target.textContent).toContain('Second edit');
  });
});
