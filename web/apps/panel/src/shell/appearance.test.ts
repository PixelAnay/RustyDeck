// The appearance consumer: a topic payload goes in, CSS variables, a style element and attributes come out.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { contrastRatio, contrastReport, mixHex, writable, type TopicState, type Writable } from '@rustydeck/sdk';
import type { Session } from '../store/session';
import { cleanAppearance, createAppearance, fontFaceCss, parseAppearance, parsePublic, resolveAppearance, sanitizeCss, scopeStyle, styleText } from './appearance';
import { lazyAppearance } from './appearance-lazy';

const live = (value: unknown): TopicState<unknown> => ({ status: 'live', value, updatedAt: 1, reason: null });
const absent: TopicState<unknown> = { status: 'loading', value: null, updatedAt: null, reason: null };

function fake() {
  const stores = new Map<string, Writable<TopicState<unknown>>>();
  const get = (id: string): Writable<TopicState<unknown>> => {
    let s = stores.get(id);
    if (!s) stores.set(id, (s = writable<TopicState<unknown>>(absent)));
    return s;
  };
  const retain = vi.fn(() => () => undefined);
  const session = { retain, topic: (id: string) => get(id) } as unknown as Session;
  return { session, retain, set: (id: string, v: unknown) => get(id).set(live(v)), gone: (id: string) => get(id).set({ status: 'unavailable', value: null, updatedAt: null, reason: 'gone' }) };
}

const roots: HTMLElement[] = [];
function setup(extra: { forcedTheme?: string | null; dark?: boolean } = {}) {
  const f = fake();
  const root = document.createElement('div');
  roots.push(root);
  const ctl = createAppearance({ session: f.session, root, prefersDark: () => extra.dark ?? true, forcedTheme: extra.forcedTheme ?? null });
  return { ...f, root, ctl };
}
afterEach(() => {
  document.head.querySelectorAll('#rd-appearance').forEach((e) => e.remove());
  roots.length = 0;
});

const TOKENS = { bg: '#fafafa', surface: '#ffffff', text: '#101010', accent: '#0a7d5a' };

describe('parsing', () => {
  it('keeps only valid fields and clamps numbers into the editor ranges', () => {
    expect(cleanAppearance({ font: 'mono', scale: 500, radius: -3, gap: 7.4, padding: 'x', border: 9, surface: 'flat', junk: 1 })).toEqual({
      font: 'mono', scale: 200, radius: 0, gap: 7, border: 4, surface: 'flat'
    });
    expect(cleanAppearance({ font: '<script>', surface: 'glass' })).toEqual({});
  });

  it('turns the topic payload into profile, pages, widgets, themes and fonts', () => {
    const ap = parseAppearance({
      appearance: { profile: { radius: 4 }, pages: { home: { gap: 20 } }, widgets: { 'home/cpu': { scale: 120 }, 'home/none': {} } },
      themes: [{ name: 'dusk', tokens: { bg: '#112233', text: 'red' }, css: '.x{}' }, { name: 'Bad Name', tokens: {} }],
      fonts: [{ id: 'f1', family: 'Fira Sans', url: '/asset/font/f1' }, { id: 'f2', family: 'Evil', url: 'https://evil.example/x.woff2' }]
    });
    expect(ap.profile).toEqual({ radius: 4 });
    expect(ap.pages.home).toEqual({ gap: 20 });
    expect(Object.keys(ap.widgets)).toEqual(['home/cpu']);
    expect(ap.themes).toEqual([{ name: 'dusk', tokens: { bg: '#112233' }, css: '.x{}' }]);
    // An external url is replaced by the agent's own font route for that id, never fetched from elsewhere.
    expect(ap.fonts).toEqual([{ id: 'f1', family: 'Fira Sans', url: '/asset/font/f1' }, { id: 'f2', family: 'Evil', url: '/asset/font/f2' }]);
  });

  it('gives the defaults for null, strings and arrays', () => {
    for (const bad of [null, 'x', [], 4]) expect(parseAppearance(bad)).toEqual({ profile: {}, pages: {}, widgets: {}, themes: [], fonts: [] });
  });

  it('reads the public settings', () => {
    expect(parsePublic({ units: 'imperial', clock24h: false, language: 'de_DE', theme: 'paper' })).toEqual({ tempUnit: 'F', clock24h: false, language: 'de-DE', theme: 'paper' });
    expect(parsePublic({ units: 'metric', clock24h: true, language: '<b>' })).toEqual({ tempUnit: 'C', clock24h: true });
    expect(parsePublic(null)).toEqual({});
  });
});

describe('css safety', () => {
  it('drops @import, external url(), script constructs and style breakouts', () => {
    const out = sanitizeCss(`@import url("https://evil.example/a.css");
      .a { background: url(https://evil.example/x.png); width: expression(alert(1)); }
      .b { background: url('/asset/abc'); }
      .c { background: url(data:image/png;base64,AAAA); }
      </style><script>x</script>`);
    expect(out).not.toMatch(/@import|evil\.example|expression|<\/?style|<script/i);
    expect(out).toContain("url('/asset/abc')");
    expect(out).toContain('url(data:image/png;base64,AAAA)');
  });

  it('writes @font-face rules for the agent font urls only', () => {
    const css = fontFaceCss([{ id: 'f1', family: 'Fira "Sans"', url: '/asset/font/f1' }]);
    expect(css).toBe('@font-face{font-family:"Fira Sans";src:url("/asset/font/f1");font-display:swap}');
  });
});

describe('scope variables', () => {
  it('uses the editor preview names and the panel names', () => {
    const v = scopeStyle({ scale: 120, radius: 4, gap: 6, padding: 20, border: 2, font: 'system' }, [], 'root');
    expect(v).toMatchObject({ '--scale': '1.2', '--radius-card': '4px', '--radius-widget': '4px', '--grid-gap': '6px', '--gap': '6px', '--card-padding': '20px', '--pad': '20px', '--card-border': '2px', '--fs-value': '1.8rem' });
    expect(v['--font-sans']).toContain('system-ui');
  });

  it('puts the font on the element itself below the root, and turns gap into the inner gap for one widget', () => {
    const v = scopeStyle({ font: 'mono', gap: 9 }, [], 'widget');
    expect(v['font-family']).toBe('var(--font-mono)');
    expect(v['--gap']).toBeUndefined();
    expect(v['--grid-gap']).toBeUndefined();
    expect(v['--inner-gap']).toBe('9px');
    expect(styleText({ a: '1', b: '2' })).toBe('a:1;b:2');
  });

  it('resolves profile, then page, then widget', () => {
    const ap = parseAppearance({ appearance: { profile: { radius: 4, gap: 4 }, pages: { p: { gap: 8 } }, widgets: { 'p/w': { radius: 0 } } } });
    expect(resolveAppearance(ap, 'p', 'w')).toEqual({ radius: 0, gap: 8 });
    expect(resolveAppearance(ap, 'q')).toEqual({ radius: 4, gap: 4 });
  });
});

describe('controller', () => {
  it('stays subscribed to both topics and uses graphite until the agent speaks', () => {
    const s = setup();
    expect(s.retain.mock.calls.map((c) => (c as unknown[])[0])).toEqual(['appearance', 'settings.public']);
    expect(s.root.getAttribute('data-theme')).toBe('graphite');
    expect(s.ctl.prefs()).toEqual({ hour12: undefined, tempUnit: 'C', language: undefined });
  });

  it('applies the chosen built-in theme live, and follows the system for "system"', () => {
    const s = setup({ dark: false });
    s.set('settings.public', { theme: 'paper' });
    expect(s.root.getAttribute('data-theme')).toBe('paper');
    s.set('settings.public', { theme: 'black' });
    expect(s.root.getAttribute('data-theme')).toBe('black');
    s.set('settings.public', { theme: 'system' });
    expect(s.root.getAttribute('data-theme')).toBe('paper');
  });

  it('applies a user theme as variables and a style element, and removes them when another theme is chosen', () => {
    const s = setup();
    s.set('appearance', { themes: [{ name: 'dusk', tokens: TOKENS, css: '.w-label { letter-spacing: 1px; } @import "x.css";' }] });
    s.set('settings.public', { theme: 'dusk' });
    expect(s.root.style.getPropertyValue('--bg')).toBe('#fafafa');
    expect(s.root.style.getPropertyValue('--accent')).toBe('#0a7d5a');
    expect(s.root.getAttribute('data-theme')).toBe('paper');
    const css = document.getElementById('rd-appearance')?.textContent ?? '';
    expect(css).toContain('letter-spacing');
    expect(css).not.toContain('@import');
    s.set('settings.public', { theme: 'graphite' });
    expect(s.root.style.getPropertyValue('--bg')).toBe('');
    expect(document.getElementById('rd-appearance')?.textContent).toBe('');
  });

  it('lets phone care Black win at night and gives the theme back afterwards', () => {
    const s = setup();
    s.set('appearance', { themes: [{ name: 'dusk', tokens: TOKENS, css: '' }] });
    s.set('settings.public', { theme: 'dusk' });
    s.ctl.setCareBlack(true);
    expect(s.root.getAttribute('data-theme')).toBe('black');
    expect(s.root.style.getPropertyValue('--bg')).toBe('');
    // A theme change while it is night does not break the night look.
    s.set('settings.public', { theme: 'paper' });
    expect(s.root.getAttribute('data-theme')).toBe('black');
    s.ctl.setCareBlack(false);
    expect(s.root.getAttribute('data-theme')).toBe('paper');
  });

  it('applies the profile to the root and per-page and per-widget scopes through style()', () => {
    const s = setup();
    s.set('appearance', {
      appearance: { profile: { radius: 4, scale: 110 }, pages: { home: { gap: 20 } }, widgets: { 'home/cpu': { radius: 0, surface: 'flat' } } },
      fonts: [{ id: 'f1', family: 'Fira Sans', url: '/asset/font/f1' }]
    });
    expect(s.root.style.getPropertyValue('--radius-widget')).toBe('4px');
    expect(s.root.style.getPropertyValue('--scale')).toBe('1.1');
    expect(s.ctl.style('home')).toContain('--gap:20px');
    expect(s.ctl.style('home', 'cpu')).toContain('--radius-widget:0px');
    expect(s.ctl.style('home', 'other')).toBe('');
    expect(s.ctl.surface('home', 'cpu')).toBe('flat');
    expect(s.ctl.surface('home', 'other')).toBe('card');
    expect(document.getElementById('rd-appearance')?.textContent).toContain('@font-face{font-family:"Fira Sans"');
  });

  it('uses a font by id or family at the profile level', () => {
    const s = setup();
    s.set('appearance', { appearance: { profile: { font: 'Fira Sans' } }, fonts: [{ id: 'f1', family: 'Fira Sans', url: '/asset/font/f1' }] });
    expect(s.root.style.getPropertyValue('--font-sans')).toBe('"Fira Sans", var(--font-sans)');
  });

  it('exposes the clock, unit and language choices', () => {
    const s = setup();
    s.set('settings.public', { units: 'imperial', clock24h: false, language: 'de' });
    expect(s.ctl.prefs()).toEqual({ hour12: true, tempUnit: 'F', language: 'de' });
    expect(s.root.getAttribute('lang')).toBe('de');
    s.set('settings.public', { units: 'metric', clock24h: true });
    expect(s.ctl.prefs()).toMatchObject({ hour12: false, tempUnit: 'C' });
  });

  it('goes back to the defaults when a topic disappears or the payload is garbage', () => {
    const s = setup();
    s.set('appearance', { appearance: { profile: { radius: 2 } } });
    s.set('settings.public', { theme: 'paper' });
    expect(s.root.style.getPropertyValue('--radius-widget')).toBe('2px');
    s.gone('appearance');
    s.gone('settings.public');
    expect(s.root.style.getPropertyValue('--radius-widget')).toBe('');
    expect(s.root.getAttribute('data-theme')).toBe('graphite');
    s.set('appearance', 'nonsense');
    s.set('settings.public', [1, 2]);
    expect(s.root.getAttribute('data-theme')).toBe('graphite');
  });

  it('lets a theme forced by the URL (editor preview) beat the owner setting', () => {
    const s = setup({ forcedTheme: 'paper' });
    s.set('settings.public', { theme: 'black' });
    expect(s.root.getAttribute('data-theme')).toBe('paper');
  });

  it('stop() removes the variables and the style element', () => {
    const s = setup();
    s.set('appearance', { appearance: { profile: { radius: 2 } } });
    s.ctl.stop();
    expect(s.root.style.getPropertyValue('--radius-widget')).toBe('');
    expect(document.getElementById('rd-appearance')).toBeNull();
  });
});

describe('lazy stand-in', () => {
  it('forwards to the real controller after the chunk loads and remembers a care request made before', async () => {
    const f = fake();
    const root = document.createElement('div');
    const lazy = lazyAppearance({ session: f.session, root, prefersDark: () => true });
    expect(lazy.prefs().tempUnit).toBe('C');
    expect(lazy.style('p')).toBe('');
    lazy.setCareBlack(true);
    for (let i = 0; i < 20 && root.getAttribute('data-theme') === null; i++) await new Promise((r) => setTimeout(r, 5));
    expect(root.getAttribute('data-theme')).toBe('black');
    f.set('settings.public', { units: 'imperial' });
    expect(lazy.prefs().tempUnit).toBe('F');
    lazy.stop();
  });
});
describe('per widget look', () => {
  const look = {
    accent: '#0a7d5a', background: '#112233', text: '#f0f0f0', opacity: 60, align: 'center', titles: false, valueScale: 150
  } as const;

  it('cleans the new keys and drops invalid values', () => {
    expect(cleanAppearance({ ...look, accent: '#ABCDEF' })).toEqual({ ...look, accent: '#abcdef' });
    expect(cleanAppearance({ background: 'transparent' })).toEqual({ background: 'transparent' });
    expect(cleanAppearance({ accent: 'red', text: '#fff', background: 'none', align: 'left', titles: 'no' })).toEqual({});
    expect(cleanAppearance({ opacity: 5, valueScale: 900 })).toEqual({ opacity: 20, valueScale: 200 });
  });

  it('turns a widget scope into CSS variables', () => {
    const v = scopeStyle(cleanAppearance(look), [], 'widget');
    expect(v['--accent']).toBe('#0a7d5a');
    expect(v['--accent-contrast']).toBeDefined();
    expect(v['--card-bg']).toBe('#112233');
    expect(v['--widget-opacity']).toBe('0.6');
    expect(v['--align']).toBe('center');
    expect(v['--justify']).toBe('center');
    expect(v['--title-display']).toBe('none');
    expect(v['--value-scale']).toBe('1.5');
    expect(scopeStyle({ align: 'end', titles: true, background: 'transparent' }, [], 'widget')).toMatchObject({
      '--justify': 'flex-end',
      '--title-display': 'block',
      '--card-bg': 'transparent'
    });
    expect(scopeStyle({}, [], 'widget')).toEqual({});
  });

  it('cascades profile, page and widget, with text resolved on the widget', () => {
    const s = setup();
    s.set('appearance', {
      appearance: {
        profile: { titles: false, text: '#cccccc', align: 'end' },
        pages: { home: { align: 'center', text: '#ffffff' } },
        widgets: { 'home/cpu': { titles: true, text: '#000000', valueScale: 80 } }
      }
    });
    expect(s.root.style.getPropertyValue('--title-display')).toBe('none');
    expect(s.root.style.getPropertyValue('--align')).toBe('end');
    expect(s.root.style.getPropertyValue('--text')).toBe('');
    expect(s.ctl.style('home')).toContain('--align:center');
    const w = s.ctl.style('home', 'cpu');
    expect(w).toContain('--title-display:block');
    expect(w).toContain('--value-scale:0.8');
    expect(w).toContain('--text:#000000');
    expect(w).toContain('--text-muted:rgba(0, 0, 0, 0.72)');
    expect(s.ctl.style('home', 'other')).toContain('--text:#ffffff');
    expect(s.ctl.style('other', 'x')).toContain('--text:#cccccc');
  });

  it('lets a profile accent beat the owner accent', () => {
    const s = setup();
    s.set('settings.public', { accent: '#112233' });
    s.set('appearance', { appearance: { profile: { accent: '#ffcc00' } } });
    expect(s.root.style.getPropertyValue('--accent')).toBe('#ffcc00');
    expect(s.root.style.getPropertyValue('--accent-contrast')).toBe('#111214');
  });

  it('reports contrast for the resolved text and background and keeps the choice', () => {
    const s = setup();
    s.set('appearance', {
      appearance: { profile: {}, pages: {}, widgets: { 'home/a': { text: '#777777', background: '#7a7a7a' }, 'home/b': { text: '#ffffff', background: '#000000' }, 'home/c': { valueScale: 90 } } }
    });
    const a = s.ctl.contrast('home', 'a');
    expect(a?.warn).toBe(true);
    expect(a?.ratio).toBeLessThan(4.5);
    expect(s.ctl.style('home', 'a')).toContain('--text:#777777');
    expect(s.ctl.contrast('home', 'b')).toEqual({ ratio: 21, warn: false });
    expect(s.ctl.contrast('home', 'c')).toBeNull();
  });
});

describe('contrast helpers in the sdk', () => {
  it('computes WCAG ratios', () => {
    expect(contrastRatio('#000000', '#ffffff')).toBeCloseTo(21, 5);
    expect(contrastReport('#777777', '#808080').warn).toBe(true);
    expect(mixHex('#ffffff', '#000000', 0.5)).toBe('#808080');
  });
});

