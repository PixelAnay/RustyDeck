import { describe, expect, it } from 'vitest';
import { KEY_PATTERN, ageText, buildExamples, parseWebhooks } from './webhooks';

describe('examples', () => {
  const base = 'http://127.0.0.1:47600/';
  it('point at the push route for the key', () => {
    const list = buildExamples(base, 'build_status', false);
    expect(list.map((e) => e.id)).toEqual(['curl', 'powershell', 'homeassistant']);
    for (const e of list) expect(e.code).toContain('http://127.0.0.1:47600/api/push/build_status');
  });
  it('adds a placeholder header, never a real key, when the key is required', () => {
    for (const e of buildExamples(base, 'k', true)) expect(e.code).toContain('YOUR_WEBHOOK_KEY');
    for (const e of buildExamples(base, 'k', false)) expect(e.code).not.toContain('YOUR_WEBHOOK_KEY');
  });
  it('builds a curl call with line continuations', () => {
    const curl = buildExamples(base, 'k', true)[0]!.code;
    expect(curl.split('\n')).toHaveLength(4);
    expect(curl).toContain('-H "Authorization: Bearer YOUR_WEBHOOK_KEY"');
  });
});

describe('keys and values', () => {
  it('validates keys', () => {
    expect(KEY_PATTERN.test('build.status-1')).toBe(true);
    expect(KEY_PATTERN.test('../x')).toBe(false);
    expect(KEY_PATTERN.test('')).toBe(false);
  });
  it('reads the state and turns non-text values into text', () => {
    const s = parseWebhooks({ requireKey: true, keySet: true, values: [{ key: 'a', value: 5, updatedAt: 1 }, { key: 'b', value: 'ok', updatedAt: 2 }, { value: 'x' }] });
    expect(s?.values).toEqual([{ key: 'a', value: '5', updatedAt: 1 }, { key: 'b', value: 'ok', updatedAt: 2 }]);
    expect(parseWebhooks({ values: [] })).toBeNull();
  });
  it('words ages plainly', () => {
    expect(ageText(1000, 2000)).toBe('just now');
    expect(ageText(0, 30_000)).toBe('30 s ago');
    expect(ageText(0, 5 * 60_000)).toBe('5 min ago');
    expect(ageText(0, 3 * 3600_000)).toBe('3 h ago');
    expect(ageText(0, 2 * 86_400_000)).toBe('2 d ago');
  });
});
