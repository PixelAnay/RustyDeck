import { describe, expect, it } from 'vitest';
import {
  BUILTIN_TOKENS,
  TOKEN_NAMES,
  checkContrast,
  cleanAppearance,
  contrastRatio,
  cssVars,
  familyFromFile,
  fontProblem,
  lintCss,
  parseAppearance,
  parseThemes,
  resolveAppearance,
  themeProblems,
  withField
} from './appearance';

describe('appearance levels', () => {
  it('clamps values and drops what is not valid', () => {
    expect(cleanAppearance({ scale: 500, radius: -3, gap: 7.6, border: 9, surface: 'flat', font: 'Fira Sans', extra: 1 })).toEqual({ scale: 200, radius: 0, gap: 8, border: 4, surface: 'flat', font: 'Fira Sans' });
    expect(cleanAppearance({ surface: 'glass', font: '<b>', scale: 'big' })).toEqual({});
    expect(cleanAppearance(null)).toEqual({});
  });
  it('inherits: profile, then page, then widget', () => {
    const file = parseAppearance({ profile: { scale: 120, radius: 4 }, pages: { home: { radius: 12 } }, widgets: { 'home/clock': { scale: 150 } } });
    expect(resolveAppearance(file, 'home')).toEqual({ scale: 120, radius: 12 });
    expect(resolveAppearance(file, 'home', 'clock')).toEqual({ scale: 150, radius: 12 });
    expect(resolveAppearance(file, 'other', 'clock')).toEqual({ scale: 120, radius: 4 });
  });
  it('clears a field back to inherit', () => {
    expect(withField({ scale: 120, gap: 4 }, 'scale', undefined)).toEqual({ gap: 4 });
    expect(withField({}, 'surface', 'flat')).toEqual({ surface: 'flat' });
  });
  it('turns fields into css variables', () => {
    expect(cssVars({ scale: 150, radius: 6, gap: 2, padding: 8, border: 0, font: 'mono' }, () => 'M')).toEqual({
      '--font': 'M',
      '--scale': '1.5',
      '--radius-card': '6px',
      '--grid-gap': '2px',
      '--card-padding': '8px',
      '--card-border': '0px'
    });
    expect(cssVars({})).toEqual({});
  });
});

describe('theme tokens', () => {
  it('computes WCAG ratios', () => {
    expect(contrastRatio('#000000', '#ffffff')).toBeCloseTo(21, 1);
    expect(contrastRatio('#777777', '#777777')).toBeCloseTo(1, 5);
  });
  it('passes the text pairs for the three built-in themes', () => {
    for (const [name, tokens] of Object.entries(BUILTIN_TOKENS)) {
      const text = checkContrast(tokens).filter((c) => c.min === 4.5 && c.fg !== 'accent-contrast');
      expect(text.filter((c) => !c.pass), name).toEqual([]);
    }
  });
  it('flags a muted text color that is too faint', () => {
    const bad = { ...BUILTIN_TOKENS.paper, 'text-muted': '#c8c4bd' };
    expect(checkContrast(bad).filter((c) => !c.pass).map((c) => c.fg)).toContain('text-muted');
  });
  it('reads themes, repairing bad colors from the default', () => {
    const file = parseThemes({ themes: [{ name: 'night', tokens: { bg: '#010203', text: 'red' }, css: 'a{}' }, { name: 'Bad Name' }] });
    expect(file.themes).toHaveLength(1);
    expect(file.themes[0]?.tokens.bg).toBe('#010203');
    expect(file.themes[0]?.tokens.text).toBe(BUILTIN_TOKENS.graphite.text);
    expect(TOKEN_NAMES.every((n) => /^#[0-9a-f]{6}$/.test(file.themes[0]!.tokens[n]))).toBe(true);
  });
  it('rejects bad names, duplicates and non-hex colors', () => {
    const theme = { name: 'a', tokens: { ...BUILTIN_TOKENS.black }, css: '' };
    expect(themeProblems(theme, [])).toEqual([]);
    expect(themeProblems({ ...theme, name: 'A b' }, [])).toEqual(['th.err.name']);
    expect(themeProblems(theme, [theme])).toEqual(['th.err.exists']);
    expect(themeProblems({ ...theme, tokens: { ...theme.tokens, bg: 'blue' } }, [])).toEqual(['th.err.color']);
  });
});

describe('custom css', () => {
  const messages = (css: string) => lintCss(css).map((p) => p.message);
  it('accepts plain CSS and asset urls', () => {
    expect(messages('.card { color: red; }\n/* note { */')).toEqual([]);
    expect(messages(".a { background: url('/asset/wall.png') } .b { src: url(data:font/woff2;base64,AAAA) }")).toEqual([]);
  });
  it('refuses imports, remote urls, script-like code and html', () => {
    expect(messages('@import "x.css";')).toEqual(['css.err.import']);
    expect(messages('.a { background: url(https://evil.example/p.png) }')).toEqual(['css.err.url']);
    expect(lintCss('.a { background: url("//evil/x") }')[0]?.detail).toBe('//evil/x');
    expect(messages('.a { width: expression(alert(1)) }')).toContain('css.err.script');
    expect(messages('</style><script>')).toContain('css.err.html');
  });
  it('catches unbalanced braces and oversized css', () => {
    expect(messages('.a { color: red;')).toEqual(['css.err.braces']);
    expect(messages('}')).toEqual(['css.err.braces']);
    expect(messages('a{}'.repeat(30_000))).toContain('css.err.size');
  });
});

describe('fonts', () => {
  it('accepts ttf, otf and woff2 up to 4 MB', () => {
    expect(fontProblem({ name: 'a.WOFF2', size: 10 })).toBeNull();
    expect(fontProblem({ name: 'a.otf', size: 4 * 1024 * 1024 })).toBeNull();
    expect(fontProblem({ name: 'a.otf', size: 4 * 1024 * 1024 + 1 })).toBe('font.err.size');
    expect(fontProblem({ name: 'a.woff', size: 10 })).toBe('font.err.type');
    expect(fontProblem({ name: 'a.ttf', size: 0 })).toBe('font.err.empty');
  });
  it('derives a safe family name', () => {
    expect(familyFromFile('Fira Sans-Bold.woff2')).toBe('Fira Sans-Bold');
    expect(familyFromFile('we"ird<name>.ttf')).toBe('we ird name');
    expect(familyFromFile('.ttf')).toBe('Custom font');
  });
});
