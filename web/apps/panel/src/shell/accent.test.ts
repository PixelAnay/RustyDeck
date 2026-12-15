// Public settings `accent` and `brightness`, and the new panel defaults that match the editor's "inherit" values.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { writable, type TopicState, type Writable } from '@rustydeck/sdk';
import type { Session } from '../store/session';
import { accentVars, contrastRatio, createAppearance, parsePublic, scopeStyle } from './appearance';

const live = (value: unknown): TopicState<unknown> => ({ status: 'live', value, updatedAt: 1, reason: null });
const absent: TopicState<unknown> = { status: 'loading', value: null, updatedAt: null, reason: null };

function setup(bridge?: () => { setBrightness?: (n: number) => void } | null) {
  const stores = new Map<string, Writable<TopicState<unknown>>>();
  const get = (id: string): Writable<TopicState<unknown>> => {
    let s = stores.get(id);
    if (!s) stores.set(id, (s = writable<TopicState<unknown>>(absent)));
    return s;
  };
  const session = { retain: () => () => undefined, topic: (id: string) => get(id) } as unknown as Session;
  const root = document.createElement('div');
  const ctl = createAppearance({ session, root, prefersDark: () => true, bridge });
  return { root, ctl, pub: (v: unknown) => get('settings.public').set(live(v)) };
}
afterEach(() => document.head.querySelectorAll('#rd-appearance').forEach((e) => e.remove()));

describe('accent', () => {
  it('accepts only #rrggbb and lowercases it', () => {
    expect(parsePublic({ accent: '#E0763A' }).accent).toBe('#e0763a');
    for (const bad of ['red', '#fff', '#12345g', 'url(x)', '#e0763a;color:red', 12]) expect(parsePublic({ accent: bad }).accent).toBeUndefined();
  });

  it('overrides --accent live and removes it again when the setting goes', () => {
    const s = setup();
    s.pub({ accent: '#2266cc' });
    expect(s.root.style.getPropertyValue('--accent')).toBe('#2266cc');
    s.pub({ accent: '#cc2288' });
    expect(s.root.style.getPropertyValue('--accent')).toBe('#cc2288');
    s.pub({});
    expect(s.root.style.getPropertyValue('--accent')).toBe('');
    expect(s.root.style.getPropertyValue('--accent-contrast')).toBe('');
  });

  it('picks readable text for the fill from the theme colors, for light and dark accents', () => {
    for (const base of ['graphite', 'paper', 'black'] as const) {
      for (const accent of ['#ffee00', '#101040', '#808080', '#e0763a', '#00aa55']) {
        const v = accentVars(accent, base);
        expect(v['--accent']).toBe(accent);
        expect(contrastRatio(accent, v['--accent-contrast'] as string)).toBeGreaterThanOrEqual(4.5);
      }
    }
    // Where the theme's own colors reach 4.5, only those are used.
    expect(['#111214', '#eceae6']).toContain(accentVars('#ffee00', 'graphite')['--accent-contrast']);
  });

  it('keeps the focus ring visible when the accent is under 3:1 on the surface', () => {
    // Dark accent on a dark surface: the ring falls back to the text color.
    expect(accentVars('#1b1c20', 'graphite')['--focus']).toBe('#eceae6');
    // A good accent leaves the ring alone.
    expect(accentVars('#e0763a', 'graphite')['--focus']).toBeUndefined();
    const s = setup();
    s.pub({ accent: '#1b1c20' });
    expect(s.root.style.getPropertyValue('--focus')).toBe('#eceae6');
  });
});

describe('brightness', () => {
  it('clamps to 0..100 and drops junk', () => {
    expect(parsePublic({ brightness: 150 }).brightness).toBe(100);
    expect(parsePublic({ brightness: -5 }).brightness).toBe(0);
    expect(parsePublic({ brightness: 42.6 }).brightness).toBe(43);
    expect(parsePublic({ brightness: '50' }).brightness).toBeUndefined();
  });

  it('calls bridge.setBrightness once per change when the bridge has it', () => {
    const setBrightness = vi.fn();
    const s = setup(() => ({ setBrightness }));
    s.pub({ brightness: 30 });
    s.pub({ brightness: 30, accent: '#2266cc' });
    expect(setBrightness).toHaveBeenCalledTimes(1);
    expect(setBrightness).toHaveBeenCalledWith(30);
    s.pub({ brightness: 80 });
    expect(setBrightness).toHaveBeenLastCalledWith(80);
  });

  it('does nothing without a bridge, without the method, or without a setting', () => {
    const none = setup();
    none.pub({ brightness: 30 });
    const old = setup(() => ({}));
    old.pub({ brightness: 30 });
    const setBrightness = vi.fn();
    const unset = setup(() => ({ setBrightness }));
    unset.pub({ theme: 'graphite' });
    expect(setBrightness).not.toHaveBeenCalled();
  });

  it('tries again later when the bridge was missing and then appears', () => {
    let bridge: { setBrightness?: (n: number) => void } | null = null;
    const s = setup(() => bridge);
    s.pub({ brightness: 30 });
    const setBrightness = vi.fn();
    bridge = { setBrightness };
    s.pub({ brightness: 30, theme: 'paper' });
    expect(setBrightness).toHaveBeenCalledWith(30);
  });
});

describe('widget gap', () => {
  it('applies a widget gap as the inner gap and leaves the grid gap alone', () => {
    expect(scopeStyle({ gap: 20 }, [], 'widget')).toEqual({ '--inner-gap': '20px' });
    expect(scopeStyle({ gap: 20 }, [], 'page')).toMatchObject({ '--gap': '20px', '--grid-gap': '20px' });
  });
});
