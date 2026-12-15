import { describe, expect, it } from 'vitest';
import { ApiClient, type FetchFn } from './api';
import { createMockAgent } from './mock';
import { phoneProblem } from './mock-phone';
import { minutesToTime, parseField, PHONE_DEFAULTS, PhoneSettings, readPhone, timeToMinutes } from './phone-settings.svelte';

interface Put {
  url: string;
  ifMatch: string | null;
  body: Record<string, unknown>;
}

function setup(hook?: (n: number) => Response | null) {
  const mock = createMockAgent();
  const puts: Put[] = [];
  const fetchFn: FetchFn = async (input, init) => {
    if (init?.method === 'PUT') {
      const headers = new Headers(init.headers);
      puts.push({ url: input, ifMatch: headers.get('If-Match'), body: JSON.parse(String(init.body)) as Record<string, unknown> });
      const r = hook?.(puts.length);
      if (r) return r;
    }
    return mock.fetch(input, init);
  };
  return { mock, puts, api: new ApiClient(fetchFn) };
}

describe('readPhone', () => {
  it('fills the phone defaults for a file that says nothing', () => {
    expect(readPhone({ schema: 1 })).toEqual(PHONE_DEFAULTS);
  });
  it('takes saved values and ignores wrong types and out of range numbers', () => {
    const v = readPhone({ idleDimSec: 300, dimLevel: 0, pinned: true, aod: 'yes', standbyAfterSec: 5000, lightOnLux: 2.5 });
    expect(v.idleDimSec).toBe(300);
    expect(v.dimLevel).toBe(PHONE_DEFAULTS.dimLevel);
    expect(v.pinned).toBe(true);
    expect(v.aod).toBe(false);
    expect(v.standbyAfterSec).toBe(60);
    expect(v.lightOnLux).toBe(2.5);
  });
});

describe('parseField', () => {
  const cur = PHONE_DEFAULTS;
  it('accepts values inside the range and scales minutes to seconds', () => {
    expect(parseField('idleDimSec', '5', cur, 60)).toEqual({ ok: true, value: 300 });
    expect(parseField('idleDimSec', '0', cur, 60)).toEqual({ ok: true, value: 0 });
    expect(parseField('idleDimSec', '1440', cur, 60)).toEqual({ ok: true, value: 86_400 });
    expect(parseField('dimLevel', ' 1 ', cur)).toEqual({ ok: true, value: 1 });
    expect(parseField('burnInPx', '4', cur)).toEqual({ ok: true, value: 4 });
    expect(parseField('lightOnLux', '2,5', cur)).toEqual({ ok: true, value: 2.5 });
  });
  it('refuses the edges just outside the range, with the range in the message', () => {
    const cases: [Parameters<typeof parseField>[0], string, number][] = [
      ['dimLevel', '0', 1],
      ['dimLevel', '101', 1],
      ['nightLevel', '', 1],
      ['burnInPx', '5', 1],
      ['burnInMinutes', '61', 1],
      ['standbyAfterSec', '9', 1],
      ['standbyAfterSec', '3601', 1],
      ['batteryHoldMin', '1441', 1],
      ['batteryRepeatHours', '169', 1],
      ['idleDimSec', '1441', 60],
      ['dimLevel', '-3', 1],
      ['dimLevel', 'abc', 1]
    ];
    for (const [key, raw, scale] of cases) {
      const r = parseField(key, raw, cur, scale);
      expect(r.ok, `${key} ${raw}`).toBe(false);
    }
    const r = parseField('standbyAfterSec', '9', cur);
    expect(r.ok ? '' : r.error).toBe('Enter a number from 10 to 3600.');
  });
  it('refuses decimals for whole-number keys', () => {
    const r = parseField('dimLevel', '12.5', cur);
    expect(r).toEqual({ ok: false, error: 'Use a whole number without decimals.' });
  });
  it('keeps the light limits apart', () => {
    expect(parseField('lightOnLux', '20', cur).ok).toBe(false);
    expect(parseField('lightOffLux', '5', cur).ok).toBe(false);
    expect(parseField('lightOffLux', '6', cur).ok).toBe(true);
  });
});

describe('times', () => {
  it('converts between minutes and HH:MM', () => {
    expect(minutesToTime(0)).toBe('00:00');
    expect(minutesToTime(22 * 60 + 5)).toBe('22:05');
    expect(minutesToTime(1439)).toBe('23:59');
    expect(timeToMinutes('07:30')).toBe(450);
    expect(timeToMinutes('24:00')).toBeNull();
    expect(timeToMinutes('')).toBeNull();
  });
});

describe('PhoneSettings', () => {
  it('loads the section and shows the phone defaults', async () => {
    const { api } = setup();
    const m = new PhoneSettings(api);
    await m.load();
    expect(m.values).toEqual(PHONE_DEFAULTS);
    expect(m.loadError).toBe('');
  });

  it('saves a change with If-Match and keeps the other keys', async () => {
    const { api, puts } = setup();
    const m = new PhoneSettings(api);
    await m.load();
    const rev = m.file?.revision;
    await m.set({ idleDimSec: 600 });
    await m.set({ pinned: true });
    expect(puts).toHaveLength(2);
    expect(puts[0]?.url).toBe('/api/config/phone');
    expect(puts[0]?.ifMatch).toBe(`\"${rev}\"`);
    expect(puts[0]?.body).toEqual({ schema: 1, idleDimSec: 600 });
    expect(puts[1]?.ifMatch).not.toBe(rev);
    expect(puts[1]?.body).toEqual({ schema: 1, idleDimSec: 600, pinned: true });
    expect(m.status).toBe('saved');
    expect(m.values?.idleDimSec).toBe(600);
  });

  it('sends edits made during a save one after the other, never two at once', async () => {
    const { api, puts } = setup();
    const m = new PhoneSettings(api);
    await m.load();
    const a = m.set({ dimLevel: 30 });
    const b = m.set({ nightLevel: 4 });
    const c = m.set({ aod: true });
    await Promise.all([a, b, c]);
    expect(puts.length).toBeGreaterThanOrEqual(2);
    expect(puts.at(-1)?.body).toEqual({ schema: 1, dimLevel: 30, nightLevel: 4, aod: true });
    const revs = puts.map((p) => p.ifMatch);
    expect(new Set(revs).size).toBe(revs.length);
    expect(m.status).toBe('saved');
  });

  it('reports a conflict with the cause, reloads the section and offers a retry', async () => {
    const { api, puts } = setup();
    const m = new PhoneSettings(api);
    await m.load();
    // Someone else saves first: the editor still holds the old revision.
    const other = await api.getConfig<Record<string, unknown>>('phone');
    await api.putConfig('phone', { schema: 1, standby: true }, other.revision);
    puts.length = 0;
    await m.set({ dimLevel: 40 });
    expect(m.status).toBe('error');
    expect(m.errorText).toBe('Another change was saved first. Reload this section and try again.');
    // The reload took the other copy.
    expect(m.values?.standby).toBe(true);
    expect(m.values?.dimLevel).toBe(PHONE_DEFAULTS.dimLevel);
    await m.set({ dimLevel: 40 });
    expect(m.status).toBe('saved');
    expect(puts.at(-1)?.body).toEqual({ schema: 1, standby: true, dimLevel: 40 });
  });

  it('shows the reason when the agent refuses the values, and Try again sends them again', async () => {
    const { api } = setup((n) => (n === 1 ? new Response(JSON.stringify({ error: 'invalid', message: 'dimLevel out of range' }), { status: 400, headers: { 'content-type': 'application/json' } }) : null));
    const m = new PhoneSettings(api);
    await m.load();
    await m.set({ dimLevel: 20 });
    expect(m.status).toBe('error');
    expect(m.errorText).toContain('Could not save');
    await m.retry();
    expect(m.status).toBe('saved');
  });

  it('reports a section that cannot be loaded', async () => {
    const fetchFn: FetchFn = async () => new Response(JSON.stringify({ error: 'unknown section' }), { status: 404, headers: { 'content-type': 'application/json' } });
    const m = new PhoneSettings(new ApiClient(fetchFn));
    await m.load();
    expect(m.loadError).not.toBe('');
    expect(m.values).toBeNull();
  });
});

describe('demo agent phone section', () => {
  it('refuses what the real agent refuses', () => {
    expect(phoneProblem({ schema: 1, dimLevel: 20, startOnBoot: true })).toBeNull();
    for (const bad of [{ dimLevel: 0 }, { pinned: 1 }, { nope: 1 }, { lightOnLux: 20, lightOffLux: 10 }, { standbyAfterSec: 9 }, []]) {
      expect(phoneProblem(bad), JSON.stringify(bad)).not.toBeNull();
    }
  });
  it('answers a bad PUT with 400 and keeps the revision', async () => {
    const { mock } = setup();
    const cur = (await (await mock.fetch('/api/config/phone')).json()) as { revision: string };
    const res = await mock.fetch('/api/config/phone', { method: 'PUT', headers: { 'If-Match': `"${cur.revision}"` }, body: JSON.stringify({ dimLevel: 0 }) });
    expect(res.status).toBe(400);
    const again = (await (await mock.fetch('/api/config/phone')).json()) as { revision: string };
    expect(again.revision).toBe(cur.revision);
  });
});
