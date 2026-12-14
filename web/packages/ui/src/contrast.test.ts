// @ts-nocheck: the script is plain JS with JSDoc and has no declaration file.
import { readFileSync } from 'node:fs';
import { describe, expect, it } from 'vitest';
import { checkContrast, parseThemes, ratio } from '../scripts/contrast.mjs';

const css = readFileSync(new URL('./tokens.css', import.meta.url), 'utf8');

describe('contrast', () => {
  it('computes known ratios', () => {
    expect(ratio('#000000', '#ffffff')).toBeCloseTo(21, 1);
    expect(ratio('#777777', '#777777')).toBeCloseTo(1, 5);
  });
  it('parses all three built-in themes', () => {
    const themes = parseThemes(css);
    expect(Object.keys(themes).sort()).toEqual(['black', 'graphite', 'paper']);
    expect(themes.black.bg).toBe('#000000');
  });
  it('passes WCAG AA for every built-in theme', () => {
    const { failures, results } = checkContrast(css);
    expect(failures).toEqual([]);
    expect(results.length).toBeGreaterThan(30);
  });
  it('fails when a token drops under AA', () => {
    const bad = css.replace('--text-muted: #5e5c57', '--text-muted: #aaa8a3');
    const { failures } = checkContrast(bad);
    expect(failures.some((f) => f.startsWith('paper: --text-muted'))).toBe(true);
  });
});
