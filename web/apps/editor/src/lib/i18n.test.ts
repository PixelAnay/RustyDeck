import { describe, expect, it } from 'vitest';
import { t } from './i18n';
import source from './i18n.ts?raw';

const entries = [...source.matchAll(/^\s*'([\w.]+)':\s*\n?\s*'((?:[^'\\]|\\.)*)',?\s*$/gm)].map((m) => ({ key: m[1] ?? '', text: m[2] ?? '' }));

describe('messages', () => {
  it('reads the dictionary from the source', () => {
    expect(entries.length).toBeGreaterThan(500);
    expect(entries.map((e) => e.key)).toContain('sc.test');
  });

  it('use no em dash or en dash (AGENTS.md UI rules)', () => {
    const bad = entries.filter((e) => /[\u2013\u2014]/.test(e.text)).map((e) => e.key);
    expect(bad).toEqual([]);
  });

  it('write placeholders as plain words in braces', () => {
    const bad = entries.filter((e) => /\{[^}]*[^\w}][^}]*\}/.test(e.text) || /\{\}/.test(e.text)).map((e) => e.key);
    expect(bad).toEqual([]);
  });

  it('fill placeholders and leave none open', () => {
    expect(t('sc.sum.keys', { chord: 'Ctrl+M' })).toBe('Presses Ctrl+M');
    expect(t('pl.reviewTitle', { name: 'OBS' })).toBe('Review OBS');
    expect(t('sc.f.steps.help', { max: 16, ms: 250 })).not.toMatch(/\{\w+\}/);
  });

  it('give every screen of this feature an explanation next to its title', () => {
    for (const key of ['sc.lead', 'wh.lead', 'cap.lead', 'plugins.lead', 'rules.lead'] as const) expect(t(key).length, key).toBeGreaterThan(20);
  });
});
