// Appearance consumer. The agent publishes two always-on topics:
//   appearance       { appearance: <appearance.toml>, themes: [<named theme>], fonts: [{id, family, url}] }
//   settings.public  { units, clock24h, language, theme }
// This file turns them into CSS variables, a style element for custom CSS and @font-face rules. Pure parsing lives
// here too so tests can feed a payload in and read variables out. The editor side is web/apps/editor/src/lib/appearance.ts.
import { writable, type Readable } from '@rustydeck/sdk';
import type { Session } from '../store/session';

// ---- Shapes ----

export type Surface = 'card' | 'flat' | 'borderless';
export interface Appearance {
  font?: string;
  scale?: number;
  radius?: number;
  gap?: number;
  padding?: number;
  border?: number;
  surface?: Surface;
}
export interface PanelTheme { name: string; tokens: Record<string, string>; css: string }
export interface PanelFont { id: string; family: string; url: string }
export interface PanelAppearance {
  profile: Appearance;
  pages: Record<string, Appearance>;
  widgets: Record<string, Appearance>;
  themes: PanelTheme[];
  fonts: PanelFont[];
}
export interface PublicSettings {
  /** 'graphite', 'paper', 'black', 'system' or the name of a user theme. */
  theme?: string;
  tempUnit?: 'C' | 'F';
  /** True when the owner chose the 24 hour clock. */
  clock24h?: boolean;
  language?: string;
  /** Owner's accent, `#rrggbb`. */
  accent?: string;
  /** Phone screen brightness, 0 to 100. Applied only through the Android bridge. */
  brightness?: number;
}

export const EMPTY_APPEARANCE: PanelAppearance = { profile: {}, pages: {}, widgets: {}, themes: [], fonts: [] };

const RANGES = {
  scale: [50, 200],
  radius: [0, 32],
  gap: [0, 32],
  padding: [0, 32],
  border: [0, 4]
} as const;
const NUMERIC = Object.keys(RANGES) as Array<keyof typeof RANGES>;
const TOKEN_NAMES = ['bg', 'surface', 'surface-raised', 'border', 'border-strong', 'text', 'text-muted', 'accent', 'accent-contrast', 'ok', 'warn', 'crit'];
const HEX = /^#[0-9a-f]{6}$/i;
const THEME_NAME = /^[a-z0-9][a-z0-9_-]{0,31}$/;
const FONT_URL = /^\/asset\/font\/[\w-]{1,128}$/;
export const BUILTIN_THEMES = ['graphite', 'paper', 'black'] as const;
export const MAX_CSS = 64 * 1024;

function rec(v: unknown): Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v) ? (v as Record<string, unknown>) : {};
}

/** Valid fields only, clamped into range, so a hand-edited file cannot break the panel. */
export function cleanAppearance(input: unknown): Appearance {
  const r = rec(input);
  const out: Appearance = {};
  if (typeof r.font === 'string' && /^[\w .-]{1,64}$/.test(r.font)) out.font = r.font;
  if (r.surface === 'card' || r.surface === 'flat' || r.surface === 'borderless') out.surface = r.surface;
  for (const k of NUMERIC) {
    const v = r[k];
    if (typeof v === 'number' && Number.isFinite(v)) out[k] = Math.min(RANGES[k][1], Math.max(RANGES[k][0], Math.round(v)));
  }
  return out;
}

function cleanMap(v: unknown): Record<string, Appearance> {
  const out: Record<string, Appearance> = Object.create(null) as Record<string, Appearance>;
  for (const [k, val] of Object.entries(rec(v))) {
    const c = cleanAppearance(val);
    if (Object.keys(c).length > 0) out[k] = c;
  }
  return out;
}

export function parseThemes(v: unknown): PanelTheme[] {
  const list = Array.isArray(v) ? v : Array.isArray(rec(v).themes) ? (rec(v).themes as unknown[]) : [];
  const out: PanelTheme[] = [];
  for (const raw of list) {
    const o = rec(raw);
    if (typeof o.name !== 'string' || !THEME_NAME.test(o.name)) continue;
    const tokens: Record<string, string> = {};
    for (const [k, val] of Object.entries(rec(o.tokens))) if (TOKEN_NAMES.includes(k) && typeof val === 'string' && HEX.test(val)) tokens[k] = val.toLowerCase();
    out.push({ name: o.name, tokens, css: typeof o.css === 'string' ? o.css.slice(0, MAX_CSS) : '' });
  }
  return out;
}

export function parseFonts(v: unknown): PanelFont[] {
  const out: PanelFont[] = [];
  for (const raw of Array.isArray(v) ? v : []) {
    const f = rec(raw);
    if (typeof f.id !== 'string' || typeof f.family !== 'string' || !/^[\w .-]{1,64}$/.test(f.family)) continue;
    // Only the agent's own font route. A relative path keeps the request on the origin that served the panel.
    const url = typeof f.url === 'string' && FONT_URL.test(f.url) ? f.url : `/asset/font/${encodeURIComponent(f.id)}`;
    if (!FONT_URL.test(url)) continue;
    out.push({ id: f.id, family: f.family, url });
  }
  return out;
}

/** `null`, a loading state or a malformed payload give the defaults. */
export function parseAppearance(raw: unknown): PanelAppearance {
  const r = rec(raw);
  const file = rec(r.appearance);
  return {
    profile: cleanAppearance(file.profile),
    pages: cleanMap(file.pages),
    widgets: cleanMap(file.widgets),
    themes: parseThemes(r.themes),
    fonts: parseFonts(r.fonts)
  };
}

export function parsePublic(raw: unknown): PublicSettings {
  const r = rec(raw);
  const out: PublicSettings = {};
  if (typeof r.theme === 'string' && r.theme !== '') out.theme = r.theme;
  if (typeof r.units === 'string') out.tempUnit = /^(imperial|us|f|fahrenheit)$/i.test(r.units) ? 'F' : 'C';
  if (typeof r.clock24h === 'boolean') out.clock24h = r.clock24h;
  if (typeof r.language === 'string' && /^[A-Za-z]{2,3}([-_][A-Za-z0-9]{2,8})*$/.test(r.language)) out.language = r.language.replace('_', '-');
  if (typeof r.accent === 'string' && HEX.test(r.accent)) out.accent = r.accent.toLowerCase();
  if (typeof r.brightness === 'number' && Number.isFinite(r.brightness)) out.brightness = Math.min(100, Math.max(0, Math.round(r.brightness)));
  return out;
}

// ---- CSS ----

/**
 * Custom CSS comes from the owner's own editor, but it is still reduced to what the panel allows: no @import, no url()
 * except the agent's own assets (artwork, fonts) and small data: images and fonts, no script-ish constructs.
 * The result is always set with textContent, never innerHTML.
 */
export function sanitizeCss(css: string): string {
  let out = css.slice(0, MAX_CSS);
  out = out.replace(/@import\b[^;{}]*;?/gi, '');
  out = out.replace(/url\(\s*(['"]?)([^'")]*)\1\s*\)/gi, (whole, _q: string, target: string) => {
    const t = target.trim();
    return t.startsWith('/asset/') || /^data:(image|font)\//i.test(t) ? whole : 'none';
  });
  out = out.replace(/expression\s*\(|javascript:|behavior\s*:|-moz-binding/gi, '');
  out = out.replace(/<\/?\s*(style|script)/gi, '');
  return out;
}

const cssString = (s: string): string => `"${s.replace(/[\\"\n\r]/g, '')}"`;

export function fontFaceCss(fonts: readonly PanelFont[]): string {
  return fonts.map((f) => `@font-face{font-family:${cssString(f.family)};src:url(${cssString(f.url)});font-display:swap}`).join('\n');
}

/** The CSS font-family value for a font id from the editor: built-ins, an uploaded font by id or family, or a plain family name. */
export function fontStack(id: string, fonts: readonly PanelFont[]): string {
  if (id === 'system') return "system-ui, -apple-system, 'Segoe UI', Roboto, sans-serif";
  if (id === 'mono') return 'var(--font-mono)';
  const hit = fonts.find((f) => f.id === id || f.family === id);
  return hit ? `${cssString(hit.family)}, var(--font-sans)` : 'var(--font-sans)';
}

const FS_BASE: Record<string, number> = { '--fs-value': 1.5, '--fs-title': 1, '--fs-body': 0.9, '--fs-label': 0.8, '--fs-micro': 0.7 };

/** Custom properties (and font-family) for one scope. Same names as the editor's preview (`cssVars`), plus the panel's own. */
export function scopeStyle(a: Appearance, fonts: readonly PanelFont[], scope: 'root' | 'page' | 'widget' = 'root'): Record<string, string> {
  const out: Record<string, string> = {};
  if (a.font !== undefined) {
    const stack = fontStack(a.font, fonts);
    out['--font'] = stack;
    if (scope === 'root') out['--font-sans'] = stack;
    else out['font-family'] = stack;
  }
  if (a.scale !== undefined) {
    const s = a.scale / 100;
    out['--scale'] = String(s);
    for (const [k, base] of Object.entries(FS_BASE)) out[k] = `${Math.round(base * s * 1000) / 1000}rem`;
  }
  if (a.radius !== undefined) {
    out['--radius-card'] = `${a.radius}px`;
    out['--radius-widget'] = `${a.radius}px`;
  }
  if (a.gap !== undefined) {
    // Profile and page: the space between widgets. Widget: the space between the parts inside that one widget.
    if (scope === 'widget') out['--inner-gap'] = `${a.gap}px`;
    else {
      out['--grid-gap'] = `${a.gap}px`;
      out['--gap'] = `${a.gap}px`;
    }
  }
  if (a.padding !== undefined) {
    out['--card-padding'] = `${a.padding}px`;
    out['--pad'] = `${a.padding}px`;
  }
  if (a.border !== undefined) out['--card-border'] = `${a.border}px`;
  return out;
}

export function styleText(vars: Record<string, string>): string {
  return Object.entries(vars).map(([k, v]) => `${k}:${v}`).join(';');
}

/** Profile, then page, then widget (the editor's `resolveAppearance`). */
export function resolveAppearance(ap: PanelAppearance, pageId: string, widgetId?: string): Appearance {
  return { ...ap.profile, ...(ap.pages[pageId] ?? {}), ...(widgetId ? (ap.widgets[`${pageId}/${widgetId}`] ?? {}) : {}) };
}

function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  const ch = (v: number): number => {
    const s = v / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * ch((n >> 16) & 255) + 0.7152 * ch((n >> 8) & 255) + 0.0722 * ch(n & 255);
}

export function contrastRatio(a: string, b: string): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x) as [number, number];
  return (hi + 0.05) / (lo + 0.05);
}

const BASE_TOKENS: Record<(typeof BUILTIN_THEMES)[number], { bg: string; surface: string; text: string }> = {
  graphite: { bg: '#111214', surface: '#1a1b1e', text: '#eceae6' },
  paper: { bg: '#f6f5f2', surface: '#ffffff', text: '#1c1b19' },
  black: { bg: '#000000', surface: '#0c0c0d', text: '#eceae6' }
};

/**
 * Variables for the owner's accent. Text on an accent fill uses whichever of the theme's own light and dark colors reads
 * better. When the accent is under 3:1 against the surface (focus ring, selected borders), the ring falls back to the text color.
 * No other color is made up.
 */
export function accentVars(accent: string, base: (typeof BUILTIN_THEMES)[number], userTokens: Record<string, string> = {}): Record<string, string> {
  const t = BASE_TOKENS[base];
  const surface = userTokens.surface ?? t.surface;
  const text = userTokens.text ?? t.text;
  const bg = userTokens.bg ?? t.bg;
  const dark = luminance(bg) <= luminance(text) ? bg : text;
  const light = dark === bg ? text : bg;
  let on = contrastRatio(accent, dark) >= contrastRatio(accent, light) ? dark : light;
  // A mid-tone accent can be under 4.5 against both theme colors. Plain black or white then reads better than either.
  if (contrastRatio(accent, on) < 4.5) on = contrastRatio(accent, '#000000') >= contrastRatio(accent, '#ffffff') ? '#000000' : '#ffffff';
  const out: Record<string, string> = { '--accent': accent, '--accent-contrast': on };
  if (contrastRatio(accent, surface) < 3) out['--focus'] = text;
  return out;
}

// ---- Controller ----

export interface AppearanceState {
  ap: PanelAppearance;
  pub: PublicSettings;
  /** Phone care asks for the Black theme (night). It beats every other theme choice. */
  careBlack: boolean;
  /** True once the agent has sent that topic. Until then the cached or default values are used. */
  loaded: { appearance: boolean; pub: boolean };
}

export interface AppearanceController {
  state: Readable<AppearanceState>;
  /** Scope for one page: `scope(pageId)`, or one widget: `scope(pageId, widgetId)`. Inline style text, empty when nothing is set. */
  style(pageId: string, widgetId?: string): string;
  /** The surface for a widget: card (default), flat or borderless. */
  surface(pageId: string, widgetId: string): Surface;
  setCareBlack(on: boolean): void;
  /** Current global choices for formatters. */
  prefs(): { hour12: boolean | undefined; tempUnit: 'C' | 'F'; language: string | undefined };
  stop(): void;
}

export interface AppearanceOptions {
  session: Session;
  root?: HTMLElement;
  doc?: Document;
  prefersDark?: () => boolean;
  /** A theme forced by the URL (editor preview). It beats the owner's setting, but not phone care. */
  forcedTheme?: string | null;
  /** The panel's own default when the agent sends no theme. */
  fallbackTheme?: (typeof BUILTIN_THEMES)[number];
  /** The phone bridge, when there is one. Brightness is only applied when it has `setBrightness`. */
  bridge?: () => { setBrightness?: (percent: number) => void } | null;
}

const STYLE_ID = 'rd-appearance';

export function createAppearance(opts: AppearanceOptions): AppearanceController {
  const doc = opts.doc ?? document;
  const root = opts.root ?? doc.documentElement;
  const dark = opts.prefersDark ?? ((): boolean => (typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)').matches : true));
  const fallback = opts.fallbackTheme ?? 'graphite';
  let cur: AppearanceState = { ap: EMPTY_APPEARANCE, pub: {}, careBlack: false, loaded: { appearance: false, pub: false } };
  const state = writable<AppearanceState>(cur);
  let applied = new Set<string>();

  const sheet = doc.createElement('style');
  sheet.id = STYLE_ID;
  doc.head.appendChild(sheet);

  function setVars(vars: Record<string, string>): void {
    for (const k of applied) if (!(k in vars)) root.style.removeProperty(k);
    applied = new Set(Object.keys(vars));
    for (const [k, v] of Object.entries(vars)) root.style.setProperty(k, v);
  }

  let sentBrightness: number | null = null;
  function applyBrightness(v: number | undefined): void {
    if (v === undefined || v === sentBrightness) return;
    const b = opts.bridge?.();
    // Browsers and old shells have no such method. Nothing is applied then, and nothing is claimed.
    if (!b || typeof b.setBrightness !== 'function') return;
    try {
      b.setBrightness(v);
      sentBrightness = v;
    } catch {
      // The shell refused. The next settings change tries again.
    }
  }

  function apply(): void {
    const { ap, pub, careBlack } = cur;
    const choice = opts.forcedTheme ?? pub.theme ?? null;
    const user = !careBlack && choice !== null ? ap.themes.find((t) => t.name === choice) : undefined;
    let base: (typeof BUILTIN_THEMES)[number] = cur.loaded.pub ? 'graphite' : fallback;
    if (careBlack) base = 'black';
    else if (user) base = luminance(user.tokens.bg ?? '#111214') > 0.4 ? 'paper' : 'graphite';
    else if (choice === 'system') base = dark() ? 'graphite' : 'paper';
    else if (choice !== null && (BUILTIN_THEMES as readonly string[]).includes(choice)) base = choice as (typeof BUILTIN_THEMES)[number];
    root.setAttribute('data-theme', base);

    const vars: Record<string, string> = {};
    if (user) for (const [k, v] of Object.entries(user.tokens)) vars[`--${k}`] = v;
    Object.assign(vars, scopeStyle(ap.profile, ap.fonts, 'root'));
    if (pub.accent) Object.assign(vars, accentVars(pub.accent, base, user?.tokens));
    setVars(vars);

    if (pub.language) root.setAttribute('lang', pub.language);
    applyBrightness(pub.brightness);
    const parts = [fontFaceCss(ap.fonts)];
    if (user && user.css) parts.push(sanitizeCss(user.css));
    sheet.textContent = parts.filter(Boolean).join('\n');
    state.set(cur);
  }

  const offs: Array<() => void> = [];
  const hold = (topic: 'appearance' | 'settings.public', take: (v: unknown) => void): void => {
    offs.push(opts.session.retain(topic));
    offs.push(
      opts.session.topic<unknown>(topic).subscribe((s) => {
        // Loading, unavailable or gone: back to the defaults, so a removed setting does not linger.
        const has = s.status === 'live' || s.status === 'stale';
        take(has ? s.value : null);
        cur = { ...cur, loaded: { ...cur.loaded, [topic === 'appearance' ? 'appearance' : 'pub']: has } };
        apply();
      })
    );
  };
  hold('appearance', (v) => (cur = { ...cur, ap: parseAppearance(v) }));
  hold('settings.public', (v) => (cur = { ...cur, pub: parsePublic(v) }));
  apply();

  return {
    state,
    style: (pageId, widgetId) => {
      const { ap } = cur;
      const scope = widgetId === undefined ? ap.pages[pageId] : ap.widgets[`${pageId}/${widgetId}`];
      return scope ? styleText(scopeStyle(scope, ap.fonts, widgetId === undefined ? 'page' : 'widget')) : '';
    },
    surface: (pageId, widgetId) => resolveAppearance(cur.ap, pageId, widgetId).surface ?? 'card',
    setCareBlack: (on) => {
      if (cur.careBlack === on) return;
      cur = { ...cur, careBlack: on };
      apply();
    },
    prefs: () => ({ hour12: cur.pub.clock24h === undefined ? undefined : !cur.pub.clock24h, tempUnit: cur.pub.tempUnit ?? 'C', language: cur.pub.language }),
    stop: () => {
      for (const off of offs) off();
      offs.length = 0;
      sheet.remove();
      setVars({});
    }
  };
}