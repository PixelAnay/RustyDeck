import { describe, expect, it, vi } from 'vitest';
import { createFormatters } from './format';
import { createI18n, pickLocale } from './i18n';
import { BRIDGE_CALLBACKS, BRIDGE_METHODS, TRANSPORT_METHODS } from './bridge';
import { combineStates, deriveTopicState, LOADING } from './topic';
import { get, readable, writable } from './store';
import en from './test-en.json';

const i18n = createI18n({ source: en });
const t = i18n.t;

describe('store', () => {
  it('starts on the first subscriber and stops on the last', () => {
    const stop = vi.fn();
    const start = vi.fn(() => stop);
    const r = readable(0, start);
    const a = r.subscribe(() => {});
    const b = r.subscribe(() => {});
    expect(start).toHaveBeenCalledTimes(1);
    a();
    expect(stop).not.toHaveBeenCalled();
    b();
    expect(stop).toHaveBeenCalledTimes(1);
  });
  it('does not notify for an equal primitive', () => {
    const w = writable(1);
    const seen: number[] = [];
    w.subscribe((v) => seen.push(v));
    w.set(1);
    w.set(2);
    expect(seen).toEqual([1, 2]);
    expect(get(w)).toBe(2);
  });
});

describe('topic state', () => {
  it('is loading without data', () => {
    expect(deriveTopicState({})).toBe(LOADING);
  });
  it('is live with data and keeps the arrival time', () => {
    expect(deriveTopicState({ data: { a: 1 }, at: 5 })).toEqual({ status: 'live', value: { a: 1 }, updatedAt: 5, reason: null });
  });
  it('is stale when the provider says so, using asOf as the age', () => {
    const s = deriveTopicState<{ stale: boolean; asOf: number }>({ data: { stale: true, asOf: 3 }, at: 9 });
    expect(s.status).toBe('stale');
    expect(s.updatedAt).toBe(3);
  });
  it('maps gone reasons', () => {
    expect(deriveTopicState({ gone: 'not_supported' }).status).toBe('unavailable');
    expect(deriveTopicState({ gone: 'needs_setup' }).reason).toBe('needs_setup');
    expect(deriveTopicState({ gone: 'error' }).status).toBe('error');
    expect(deriveTopicState({ gone: 'error', data: { a: 1 }, at: 2 }).status).toBe('stale');
  });
  it('combines with a fixed precedence', () => {
    const live = deriveTopicState({ data: 1, at: 1 });
    expect(combineStates([live, LOADING]).state).toBe('loading');
    expect(combineStates([live, deriveTopicState({ gone: 'error' })]).state).toBe('error');
    expect(combineStates([live, deriveTopicState({ gone: 'permission' })]).state).toBe('unavailable');
    expect(combineStates([live], true).state).toBe('needs-setup');
    expect(combineStates([deriveTopicState({ gone: 'needs_setup' })]).state).toBe('needs-setup');
    expect(combineStates([]).state).toBe('live');
  });
});

describe('formatters', () => {
  const f = createFormatters('en-US', t, () => 1_000_000);
  it('puts a no-break space between value and unit', () => {
    expect(f.percent(12.4)).toBe('12\u00a0%');
    expect(f.temperature(47)).toBe('47\u00a0\u00b0C');
    expect(f.temperature(0, 'F')).toBe('32\u00a0\u00b0F');
    expect(f.bytes(8_800_000_000)).toBe('8.8\u00a0GB');
    expect(f.rate(512)).toBe('512\u00a0B/s');
    expect(f.rate(3_200_000)).toBe('3.2\u00a0MB/s');
  });
  it('formats durations', () => {
    expect(f.duration(45)).toBe('45\u00a0s');
    expect(f.duration(200)).toBe('3\u00a0min 20\u00a0s');
    expect(f.duration(3900)).toBe('1\u00a0h 05\u00a0min');
  });
  it('never turns unknown into zero', () => {
    for (const fn of [f.percent, f.bytes, f.rate, f.temperature, f.duration, f.relative, f.number] as Array<(v: null) => string>) {
      expect(fn(null)).toBe('No data');
    }
    expect(f.percent(Number.NaN)).toBe('No data');
  });
  it('says how old a value is', () => {
    expect(f.relative(1_000_000 - 3_000)).toBe('just now');
    expect(f.relative(1_000_000 - 30_000)).toBe('30 s ago');
    expect(f.relative(1_000_000 - 120_000)).toBe('2 min ago');
    expect(f.relative(1_000_000 - 3_700_000)).toBe('1 h ago');
  });
  it('uses the locale for decimals', () => {
    expect(createFormatters('de-DE', t).number(3.5)).toBe('3,5');
  });
});

describe('i18n', () => {
  it('interpolates and keeps unknown variables visible', () => {
    expect(t('test.hello', { name: 'Ana' })).toBe('Hello Ana');
    expect(t('test.hello')).toBe('Hello {name}');
  });
  it('picks plural forms', () => {
    expect(t('test.items', { n: 1 })).toBe('1 item');
    expect(t('test.items', { n: 3 })).toBe('3 items');
  });
  it('returns the key when it is missing', () => {
    expect(t('nope.missing')).toBe('nope.missing');
  });
  it('loads a language lazily and falls back to English per key', async () => {
    const loader = vi.fn(async () => ({ default: { 'test.hello': 'Hallo {name}' } }));
    const x = createI18n({ source: en, loaders: { de: loader } });
    expect(loader).not.toHaveBeenCalled();
    expect(await x.setLocale('de-AT')).toBe('de');
    expect(loader).toHaveBeenCalledTimes(1);
    expect(x.t('test.hello', { name: 'Ana' })).toBe('Hallo Ana');
    expect(x.t('common.noData')).toBe('No data');
    await x.setLocale('de');
    expect(loader).toHaveBeenCalledTimes(1);
  });
  it('stays on the current language when a loader fails', async () => {
    const warn = vi.spyOn(console, 'warn').mockImplementation(() => {});
    const x = createI18n({ source: en, loaders: { fr: () => Promise.reject(new Error('offline')) } });
    expect(await x.setLocale('fr')).toBe('en');
    warn.mockRestore();
  });
  it('picks the closest available locale', () => {
    expect(pickLocale('pt-BR', ['en', 'pt'])).toBe('pt');
    expect(pickLocale('ja', ['en', 'pt'])).toBe('en');
  });
});

describe('bridge definition', () => {
  it('has no duplicate names', () => {
    for (const list of [BRIDGE_METHODS, BRIDGE_CALLBACKS, TRANSPORT_METHODS]) expect(new Set(list).size).toBe(list.length);
  });
  it('lists the methods and callbacks of the blueprint, including phone care', () => {
    expect(BRIDGE_METHODS.length).toBe(28);
    for (const m of ['route', 'vibrate', 'wake', 'careSettings', 'setCareSettings', 'careState', 'setPcLocked', 'setStartOnBoot']) expect(BRIDGE_METHODS).toContain(m);
    expect(BRIDGE_CALLBACKS).toEqual(['onLifecycle', 'onKey', 'onBack', 'onSensor', 'onUpdate', 'onPair', 'onCare', 'onBatteryCare']);
  });
});

describe('derivedList', () => {
  it('combines stores in order and follows changes', async () => {
    const { derivedList } = await import('./store');
    const a = writable(1);
    const b = writable('x');
    const seen: unknown[] = [];
    const off = derivedList<number | string>([a, b]).subscribe((v) => seen.push(v));
    a.set(2);
    off();
    expect(seen[seen.length - 1]).toEqual([2, 'x']);
    expect(get(derivedList([]))).toEqual([]);
  });
});

describe('owner settings in formatters', () => {
  it('uses the 12 or 24 hour choice unless the call says otherwise', () => {
    const noon = Date.UTC(2024, 0, 1, 15, 5);
    const fmt = (hour12?: boolean) => createFormatters('en-US', t, () => 0, () => ({ hour12 }));
    const tz = (s: string): string => s.replace(/\u202f/g, ' ');
    expect(tz(fmt(false).time(noon))).toMatch(/^\d{2}:\d{2}$/);
    expect(tz(fmt(true).time(noon))).toMatch(/(AM|PM)$/);
    expect(tz(fmt(true).time(noon, { hour12: false }))).toMatch(/^\d{2}:\d{2}$/);
    expect(fmt(true).prefs().hour12).toBe(true);
  });

  it('uses the unit system for temperatures unless the call says otherwise', () => {
    const f = createFormatters('en-US', t, () => 0, () => ({ tempUnit: 'F' }));
    expect(f.temperature(20)).toBe('68\u00a0\u00b0F');
    expect(f.temperature(20, 'C')).toBe('20\u00a0\u00b0C');
    expect(createFormatters('en-US', t).temperature(20)).toBe('20\u00a0\u00b0C');
  });

  it('reads the language when it is formatted, so a change shows without a reload', () => {
    let locale = 'en-US';
    const f = createFormatters(() => locale, t);
    expect(f.number(1234.5)).toBe('1,234.5');
    locale = 'de-DE';
    expect(f.number(1234.5)).toBe('1.234,5');
  });
});

describe('reasons that mean setup', () => {
  it('shows needs-setup, with the real reason, for an integration that is off or set up wrongly', () => {
    const gone = (reason: string) => ({ status: 'unavailable' as const, value: null, updatedAt: null, reason });
    expect(combineStates([gone('not_configured')])).toEqual({ state: 'needs-setup', reason: 'not_configured', updatedAt: null });
    expect(combineStates([gone('invalid_config')]).state).toBe('needs-setup');
    expect(combineStates([gone('not_supported')]).state).toBe('unavailable');
  });
});
