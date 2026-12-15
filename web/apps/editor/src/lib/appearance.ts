// Customization levels 2 to 5 (BLUEPRINT.md 13.5): appearance overrides, theme tokens, fonts and custom CSS.
import type { MessageKey } from './i18n';

// ---- Appearance: profile, page and widget level. A missing field means "inherit". ----

export type Surface = 'card' | 'flat' | 'borderless';
export const SURFACES: readonly Surface[] = ['card', 'flat', 'borderless'];

export interface Appearance {
  /** A font id: 'system', 'mono' or the family name of an uploaded font. */
  font?: string;
  /** Size scale in percent, 50 to 200. */
  scale?: number;
  /** Corner radius in px, 0 to 32. */
  radius?: number;
  /** Space between widgets in px, 0 to 32. */
  gap?: number;
  /** Space inside a widget in px, 0 to 32. */
  padding?: number;
  /** Border width in px, 0 to 4. */
  border?: number;
  surface?: Surface;
  /** Accent color as #rrggbb. */
  accent?: string;
  /** Widget background: #rrggbb or 'transparent'. */
  background?: string;
  /** Text color as #rrggbb. */
  text?: string;
  /** Widget opacity in percent, 20 to 100. */
  opacity?: number;
  /** Content alignment inside the widget. */
  align?: Align;
  /** Whether the widget title is shown. */
  titles?: boolean;
  /** Size of the main value in percent, 50 to 200. */
  valueScale?: number;
}

export type Align = 'start' | 'center' | 'end';
export const ALIGNS: readonly Align[] = ['start', 'center', 'end'];

export type AppearanceKey = keyof Appearance;

export interface NumberRange {
  key: 'scale' | 'radius' | 'gap' | 'padding' | 'border' | 'opacity' | 'valueScale';
  label: MessageKey;
  min: number;
  max: number;
  step: number;
  unit: string;
  /** What "inherit" resolves to at the profile level, to show next to the control. */
  base: number;
}

export const RANGES: readonly NumberRange[] = [
  { key: 'scale', label: 'ap.scale', min: 50, max: 200, step: 5, unit: '%', base: 100 },
  { key: 'radius', label: 'ap.radius', min: 0, max: 32, step: 1, unit: 'px', base: 10 },
  { key: 'gap', label: 'ap.gap', min: 0, max: 32, step: 1, unit: 'px', base: 8 },
  { key: 'padding', label: 'ap.padding', min: 0, max: 32, step: 1, unit: 'px', base: 12 },
  { key: 'border', label: 'ap.border', min: 0, max: 4, step: 1, unit: 'px', base: 0 }
];

/** The two numbers that only the per-widget Look tab edits. Settings keeps showing RANGES only. */
export const LOOK_RANGES: readonly NumberRange[] = [
  { key: 'opacity', label: 'lk.opacity', min: 20, max: 100, step: 5, unit: '%', base: 100 },
  { key: 'valueScale', label: 'lk.valueScale', min: 50, max: 200, step: 5, unit: '%', base: 100 }
];

export interface AppearanceFile {
  schema: number;
  profile: Appearance;
  /** Page id to overrides. */
  pages: Record<string, Appearance>;
  /** "pageId/widgetId" to overrides. */
  widgets: Record<string, Appearance>;
}

export const BUILTIN_FONTS: readonly { id: string; label: MessageKey }[] = [
  { id: 'system', label: 'ap.font.system' },
  { id: 'mono', label: 'ap.font.mono' }
];

/** Keeps only valid fields, clamped into range, so a hand-edited file cannot break the panel. */
export function cleanAppearance(input: unknown): Appearance {
  const r = typeof input === 'object' && input !== null ? (input as Record<string, unknown>) : {};
  const out: Appearance = {};
  if (typeof r.font === 'string' && /^[\w .-]{1,64}$/.test(r.font)) out.font = r.font;
  if (typeof r.surface === 'string' && (SURFACES as readonly string[]).includes(r.surface)) out.surface = r.surface as Surface;
  if (typeof r.accent === 'string' && isHex(r.accent)) out.accent = r.accent.toLowerCase();
  if (typeof r.text === 'string' && isHex(r.text)) out.text = r.text.toLowerCase();
  if (typeof r.background === 'string') {
    if (r.background === 'transparent') out.background = 'transparent';
    else if (isHex(r.background)) out.background = r.background.toLowerCase();
  }
  if (typeof r.align === 'string' && (ALIGNS as readonly string[]).includes(r.align)) out.align = r.align as Align;
  if (typeof r.titles === 'boolean') out.titles = r.titles;
  for (const range of [...RANGES, ...LOOK_RANGES]) {
    const v = r[range.key];
    if (typeof v === 'number' && Number.isFinite(v)) out[range.key] = Math.min(range.max, Math.max(range.min, Math.round(v)));
  }
  return out;
}

export function parseAppearance(data: unknown): AppearanceFile {
  const r = typeof data === 'object' && data !== null ? (data as Record<string, unknown>) : {};
  const map = (v: unknown): Record<string, Appearance> => {
    const out: Record<string, Appearance> = {};
    if (typeof v === 'object' && v !== null) {
      for (const [k, val] of Object.entries(v)) {
        const clean = cleanAppearance(val);
        if (Object.keys(clean).length > 0) out[k] = clean;
      }
    }
    return out;
  };
  return { schema: typeof r.schema === 'number' ? r.schema : 1, profile: cleanAppearance(r.profile), pages: map(r.pages), widgets: map(r.widgets) };
}

/** Sets or clears (value undefined = inherit) one field. Returns a new object, never mutates. */
export function withField<K extends AppearanceKey>(a: Appearance, key: K, value: Appearance[K] | undefined): Appearance {
  const next: Appearance = { ...a };
  if (value === undefined) delete next[key];
  else next[key] = value;
  return next;
}

/** What a widget ends up with: profile, then page, then widget. */
export function resolveAppearance(file: AppearanceFile, pageId: string, widgetId?: string): Appearance {
  return { ...file.profile, ...(file.pages[pageId] ?? {}), ...(widgetId ? (file.widgets[`${pageId}/${widgetId}`] ?? {}) : {}) };
}

/** CSS variables for a preview box. The panel applies the same names. */
export function cssVars(a: Appearance, fontFamily: (id: string) => string = (id) => id): Record<string, string> {
  const out: Record<string, string> = {};
  if (a.font) out['--font'] = fontFamily(a.font);
  if (a.scale !== undefined) out['--scale'] = String(a.scale / 100);
  if (a.radius !== undefined) out['--radius-card'] = `${a.radius}px`;
  if (a.gap !== undefined) out['--grid-gap'] = `${a.gap}px`;
  if (a.padding !== undefined) out['--card-padding'] = `${a.padding}px`;
  if (a.border !== undefined) out['--card-border'] = `${a.border}px`;
  if (a.accent !== undefined) out['--accent'] = a.accent;
  if (a.background !== undefined) out['--card-bg'] = a.background;
  if (a.text !== undefined) out['--text'] = a.text;
  if (a.opacity !== undefined) out['--card-opacity'] = String(a.opacity / 100);
  if (a.align !== undefined) out['--card-align'] = a.align;
  if (a.valueScale !== undefined) out['--value-scale'] = String(a.valueScale / 100);
  return out;
}

/** CSS font-family for a font id, for previews. */
export function fontCss(id: string): string {
  if (id === 'system') return 'system-ui, sans-serif';
  if (id === 'mono') return 'ui-monospace, Consolas, monospace';
  return `"${id}", system-ui, sans-serif`;
}

// ---- Theme tokens ----

export const TOKEN_NAMES = [
  'bg', 'surface', 'surface-raised', 'border', 'border-strong', 'text', 'text-muted', 'accent', 'accent-contrast', 'ok', 'warn', 'crit'
] as const;
export type TokenName = (typeof TOKEN_NAMES)[number];
export type Tokens = Record<TokenName, string>;

export const TOKEN_LABEL: Record<TokenName, MessageKey> = {
  bg: 'tk.bg',
  surface: 'tk.surface',
  'surface-raised': 'tk.surfaceRaised',
  border: 'tk.border',
  'border-strong': 'tk.borderStrong',
  text: 'tk.text',
  'text-muted': 'tk.textMuted',
  accent: 'tk.accent',
  'accent-contrast': 'tk.accentContrast',
  ok: 'tk.ok',
  warn: 'tk.warn',
  crit: 'tk.crit'
};

/** The built-in themes, as starting points for "Copy and edit". Values match web/packages/ui tokens.css. */
export const BUILTIN_TOKENS: Record<'paper' | 'graphite' | 'black', Tokens> = {
  paper: { bg: '#f6f5f2', surface: '#ffffff', 'surface-raised': '#ffffff', border: '#ddd9d2', 'border-strong': '#8a867e', text: '#1c1b19', 'text-muted': '#5e5c57', accent: '#b4531f', 'accent-contrast': '#ffffff', ok: '#2f7a4c', warn: '#8a6a12', crit: '#b3342a' },
  graphite: { bg: '#111214', surface: '#1a1b1e', 'surface-raised': '#232428', border: '#2e3034', 'border-strong': '#6f6d68', text: '#eceae6', 'text-muted': '#9c9a94', accent: '#e0763a', 'accent-contrast': '#111214', ok: '#5baf7a', warn: '#d8b24a', crit: '#e05a4f' },
  black: { bg: '#000000', surface: '#0c0c0d', 'surface-raised': '#1a1b1e', border: '#2e3034', 'border-strong': '#6f6d68', text: '#eceae6', 'text-muted': '#9c9a94', accent: '#e0763a', 'accent-contrast': '#111214', ok: '#5baf7a', warn: '#d8b24a', crit: '#e05a4f' }
};

export interface UserTheme {
  /** File name: lower case letters, digits, dash, underscore. */
  name: string;
  tokens: Tokens;
  /** Custom CSS loaded after the built-in CSS. */
  css: string;
}

export interface ThemesFile {
  schema: number;
  themes: UserTheme[];
}

export const THEME_NAME = /^[a-z0-9][a-z0-9_-]{0,31}$/;
export const HEX = /^#[0-9a-f]{6}$/i;

export function isHex(v: string): boolean {
  return HEX.test(v);
}

function channel(v: number): number {
  const s = v / 255;
  return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
}

export function luminance(hex: string): number {
  const n = parseInt(hex.slice(1), 16);
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}

/** WCAG contrast ratio, 1 to 21. */
export function contrastRatio(a: string, b: string): number {
  const la = luminance(a);
  const lb = luminance(b);
  return (Math.max(la, lb) + 0.05) / (Math.min(la, lb) + 0.05);
}

export interface ContrastCheck {
  fg: TokenName;
  bg: TokenName;
  min: number;
  ratio: number;
  pass: boolean;
}

/** Text pairs need 4.5, status colors and strong borders on a surface need 3 (DESIGN.md accessibility rules). */
const PAIRS: readonly [TokenName, TokenName, number][] = [
  ['text', 'bg', 4.5],
  ['text', 'surface', 4.5],
  ['text-muted', 'bg', 4.5],
  ['text-muted', 'surface', 4.5],
  ['accent-contrast', 'accent', 4.5],
  ['accent', 'surface', 3],
  ['ok', 'surface', 3],
  ['warn', 'surface', 3],
  ['crit', 'surface', 3],
  ['border-strong', 'surface', 3]
];

export function checkContrast(tokens: Tokens): ContrastCheck[] {
  return PAIRS.filter(([fg, bg]) => isHex(tokens[fg]) && isHex(tokens[bg])).map(([fg, bg, min]) => {
    const ratio = contrastRatio(tokens[fg], tokens[bg]);
    return { fg, bg, min, ratio: Math.round(ratio * 100) / 100, pass: ratio >= min };
  });
}

export function parseThemes(data: unknown): ThemesFile {
  const r = typeof data === 'object' && data !== null ? (data as Record<string, unknown>) : {};
  const themes: UserTheme[] = [];
  for (const raw of Array.isArray(r.themes) ? r.themes : []) {
    const o = raw as Record<string, unknown> | null;
    if (!o || typeof o.name !== 'string' || !THEME_NAME.test(o.name)) continue;
    const given = typeof o.tokens === 'object' && o.tokens !== null ? (o.tokens as Record<string, unknown>) : {};
    const tokens = { ...BUILTIN_TOKENS.graphite };
    for (const name of TOKEN_NAMES) {
      const v = given[name];
      if (typeof v === 'string' && isHex(v)) tokens[name] = v.toLowerCase();
    }
    themes.push({ name: o.name, tokens, css: typeof o.css === 'string' ? o.css : '' });
  }
  return { schema: typeof r.schema === 'number' ? r.schema : 1, themes };
}

export function themeProblems(theme: UserTheme, others: readonly UserTheme[]): MessageKey[] {
  const out: MessageKey[] = [];
  if (!THEME_NAME.test(theme.name)) out.push('th.err.name');
  else if (others.some((o) => o.name === theme.name)) out.push('th.err.exists');
  for (const name of TOKEN_NAMES) {
    if (!isHex(theme.tokens[name])) {
      out.push('th.err.color');
      break;
    }
  }
  return out;
}

// ---- Custom CSS ----

export const MAX_CSS_BYTES = 64 * 1024;

export interface CssProblem {
  message: MessageKey;
  /** The offending fragment, shown as text. */
  detail?: string;
}

/**
 * Checks custom CSS before it is saved. The panel's CSP is the real guard (url() only from the agent's own assets);
 * this tells the user early, in plain words, instead of letting the style silently not load.
 */
export function lintCss(css: string): CssProblem[] {
  const out: CssProblem[] = [];
  if (new TextEncoder().encode(css).length > MAX_CSS_BYTES) out.push({ message: 'css.err.size' });
  if (/@import\b/i.test(css)) out.push({ message: 'css.err.import' });
  if (/<\/?style|<script/i.test(css)) out.push({ message: 'css.err.html' });
  if (/expression\s*\(|javascript:|behavior\s*:|-moz-binding/i.test(css)) out.push({ message: 'css.err.script' });
  for (const match of css.matchAll(/url\(\s*(['"]?)([^'")]*)\1\s*\)/gi)) {
    const target = (match[2] ?? '').trim();
    if (!target.startsWith('/asset/') && !target.startsWith('data:image/') && !target.startsWith('data:font/')) {
      out.push({ message: 'css.err.url', detail: target.slice(0, 60) });
    }
  }
  let depth = 0;
  for (const ch of css.replace(/\/\*[\s\S]*?\*\//g, '')) {
    if (ch === '{') depth += 1;
    else if (ch === '}') depth -= 1;
    if (depth < 0) break;
  }
  if (depth !== 0) out.push({ message: 'css.err.braces' });
  return out;
}

// ---- Fonts ----

export const MAX_FONT_BYTES = 4 * 1024 * 1024;
export const FONT_EXTENSIONS = ['ttf', 'otf', 'woff2'] as const;

export interface FontEntry {
  id: string;
  /** The family name panels use in CSS. */
  family: string;
  bytes: number;
}

export function fontProblem(file: { name: string; size: number }): MessageKey | null {
  const ext = file.name.split('.').pop()?.toLowerCase() ?? '';
  if (!(FONT_EXTENSIONS as readonly string[]).includes(ext)) return 'font.err.type';
  if (file.size === 0) return 'font.err.empty';
  if (file.size > MAX_FONT_BYTES) return 'font.err.size';
  return null;
}

/** A family name from a file name: "Fira Sans-Bold.woff2" becomes "Fira Sans-Bold". */
export function familyFromFile(name: string): string {
  const base = name.replace(/\.[^.]+$/, '').replace(/[^\w .-]+/g, ' ').replace(/\s+/g, ' ').trim();
  return base.slice(0, 64) || 'Custom font';
}

export function parseFonts(body: unknown): FontEntry[] | null {
  const list = typeof body === 'object' && body !== null ? (body as Record<string, unknown>).fonts : undefined;
  if (!Array.isArray(list)) return null;
  return list.flatMap((raw) => {
    const f = raw as Record<string, unknown> | null;
    return f && typeof f.id === 'string' && typeof f.family === 'string' ? [{ id: f.id, family: f.family, bytes: typeof f.bytes === 'number' ? f.bytes : 0 }] : [];
  });
}

export function formatBytes(n: number): string {
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${Math.round(n / 1024)} KB`;
  return `${(n / (1024 * 1024)).toFixed(1)} MB`;
}
