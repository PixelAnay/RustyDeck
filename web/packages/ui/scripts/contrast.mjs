// WCAG 2.x contrast check over the theme tokens in src/tokens.css. Exits 1 when any text pairing is under AA.
// Usage: node scripts/contrast.mjs [path-to-tokens.css]
import { readFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';

/** Text pairings every theme must meet. Status text (--crit) is never set on --surface-raised: toasts use --text with a status icon.
 * Each entry is [foreground token, background token, minimum ratio]. */
export const PAIRS = [
  ['text', 'bg', 4.5], ['text', 'surface', 4.5], ['text', 'surface-raised', 4.5],
  ['text-muted', 'bg', 4.5], ['text-muted', 'surface', 4.5], ['text-muted', 'surface-raised', 4.5],
  ['accent', 'bg', 4.5], ['accent', 'surface', 4.5],
  ['accent-contrast', 'accent', 4.5],
  ['ok', 'bg', 4.5], ['ok', 'surface', 4.5],
  ['warn', 'bg', 4.5], ['warn', 'surface', 4.5],
  ['crit', 'bg', 4.5], ['crit', 'surface', 4.5]
];

function channel(c) {
  const s = c / 255;
  return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
}

export function luminance(hex) {
  const m = /^#([0-9a-f]{6})$/i.exec(hex.trim());
  if (!m) throw new Error(`not a 6-digit hex color: ${hex}`);
  const n = parseInt(m[1], 16);
  return 0.2126 * channel((n >> 16) & 255) + 0.7152 * channel((n >> 8) & 255) + 0.0722 * channel(n & 255);
}

export function ratio(a, b) {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}

/** Returns { themeName: { token: '#rrggbb' } } for every [data-theme='x'] block. */
export function parseThemes(css) {
  const themes = {};
  const stripped = css.replace(/\/\*[\s\S]*?\*\//g, '');
  for (const m of stripped.matchAll(/([^{}]+)\{([^{}]*)\}/g)) {
    const names = [...m[1].matchAll(/\[data-theme=['"]([a-z0-9-]+)['"]\]/g)].map((x) => x[1]);
    if (names.length === 0) continue;
    const vars = {};
    for (const d of m[2].matchAll(/--([a-z-]+)\s*:\s*([^;]+);/g)) vars[d[1]] = d[2].trim();
    for (const name of names) themes[name] = { ...(themes[name] ?? {}), ...vars };
  }
  return themes;
}

/** Returns an array of failures and the full result list. */
export function checkContrast(css, required = ['graphite', 'paper', 'black']) {
  const themes = parseThemes(css);
  const results = [];
  const failures = [];
  for (const name of required) {
    const t = themes[name];
    if (!t) {
      failures.push(`theme "${name}" is missing`);
      continue;
    }
    for (const [fg, bg, min] of PAIRS) {
      if (!t[fg] || !t[bg]) {
        failures.push(`${name}: token --${t[fg] ? bg : fg} is missing`);
        continue;
      }
      const r = ratio(t[fg], t[bg]);
      results.push({ theme: name, fg, bg, ratio: r, min });
      if (r < min) failures.push(`${name}: --${fg} on --${bg} is ${r.toFixed(2)}:1, needs ${min}:1`);
    }
  }
  return { results, failures };
}

const self = fileURLToPath(import.meta.url);
if (process.argv[1] && pathToFileURL(process.argv[1]).href === import.meta.url) {
  const file = process.argv[2] ?? join(dirname(self), '..', 'src', 'tokens.css');
  const { results, failures } = checkContrast(readFileSync(file, 'utf8'));
  for (const r of results) console.log(`${r.theme.padEnd(9)} --${r.fg} on --${r.bg}: ${r.ratio.toFixed(2)}:1`);
  if (failures.length > 0) {
    for (const f of failures) console.error(`FAIL ${f}`);
    process.exit(1);
  }
  console.log(`contrast ok: ${results.length} pairings meet WCAG AA`);
}


