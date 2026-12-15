import { describe, expect, it } from 'vitest';
import { ApiClient, ApiError, type FetchFn } from './api';
import { AgentUnavailableError } from './api';
import { createMockAgent } from './mock';
import { DEMO_OFFLINE_QUERY, weatherProblem, weatherSearch } from './mock-weather';
import {
  coordsText,
  DEBOUNCE_MS,
  parsePlaces,
  placeWhere,
  readWeather,
  searchErrorText,
  WeatherSettings,
  type PlaceHit,
  type Timers
} from './weather-settings.svelte';

interface Put {
  ifMatch: string | null;
  body: Record<string, unknown>;
}

function setup(failPut?: (n: number) => Response | null) {
  const mock = createMockAgent();
  const puts: Put[] = [];
  const searches: string[] = [];
  const fetchFn: FetchFn = async (input, init) => {
    if (init?.method === 'PUT') {
      const headers = new Headers(init.headers);
      puts.push({ ifMatch: headers.get('If-Match'), body: JSON.parse(String(init.body)) as Record<string, unknown> });
      const fail = failPut?.(puts.length);
      if (fail) return fail;
    }
    if (input.includes('/api/weather/search')) searches.push(decodeURIComponent(input.split('q=')[1] ?? ''));
    return mock.fetch(input, init);
  };
  const fake = fakeTimers();
  return { puts, searches, fake, api: new ApiClient(fetchFn) };
}

/** Timers that run only when the test says so. */
function fakeTimers() {
  const pending = new Map<number, { fn: () => void; ms: number }>();
  let next = 1;
  const timers: Timers = {
    set: (fn, ms) => {
      const id = next++;
      pending.set(id, { fn, ms });
      return id;
    },
    clear: (h) => void pending.delete(h as number)
  };
  return {
    timers,
    count: () => pending.size,
    lastMs: () => [...pending.values()].at(-1)?.ms,
    fire: () => {
      const all = [...pending.values()];
      pending.clear();
      for (const p of all) p.fn();
    }
  };
}

const OSLO: PlaceHit = { name: 'Oslo', region: 'Oslo', country: 'Norway', lat: 59.91, lon: 10.75 };

async function settle(): Promise<void> {
  await new Promise((r) => setTimeout(r, 0));
}

describe('readWeather', () => {
  it('is off with no place for a file that says nothing', () => {
    expect(readWeather({ schema: 1 })).toEqual({ enabled: false, place: null });
  });
  it('reads a saved place and the switch', () => {
    expect(readWeather({ enabled: true, place: { name: 'Oslo', lat: 59.91, lon: 10.75 } })).toEqual({
      enabled: true,
      place: { name: 'Oslo', lat: 59.91, lon: 10.75 }
    });
  });
  it('treats a place outside its ranges or with an empty name as not set', () => {
    expect(readWeather({ place: { name: 'X', lat: 91, lon: 0 } }).place).toBeNull();
    expect(readWeather({ place: { name: '', lat: 0, lon: 0 } }).place).toBeNull();
    expect(readWeather({ place: { name: 'X', lat: 0, lon: 181 } }).place).toBeNull();
  });
});

describe('parsePlaces and labels', () => {
  it('keeps valid places, drops the rest, caps at 8', () => {
    const list = Array.from({ length: 10 }, (_, i) => ({ name: `P${i}`, region: null, country: 'X', lat: i, lon: i }));
    const out = parsePlaces([{ nope: 1 }, ...list]);
    expect(out).toHaveLength(8);
    expect(out[0]?.name).toBe('P0');
    expect(out[0]?.region).toBeNull();
  });
  it('refuses an answer that is not a list', () => {
    expect(() => parsePlaces({ places: [] })).toThrow(ApiError);
  });
  it('writes "Region, Country" and skips what is unknown or repeats the name', () => {
    expect(placeWhere(OSLO)).toBe('Norway');
    expect(placeWhere({ name: 'Berlin', region: 'New Hampshire', country: 'United States' })).toBe('New Hampshire, United States');
    expect(placeWhere({ name: 'X', region: null, country: null })).toBe('');
    expect(coordsText({ name: 'Oslo', lat: 59.914, lon: 10.7522 })).toBe('59.91, 10.75');
  });
});

describe('searchErrorText', () => {
  it('names the cause and the next step for each status', () => {
    expect(searchErrorText(new ApiError('x', 429))).toMatch(/Wait 10 seconds/);
    expect(searchErrorText(new ApiError('x', 400))).toMatch(/2 to 80/);
    expect(searchErrorText(new ApiError('x', 502))).toMatch(/internet connection/);
    expect(searchErrorText(new AgentUnavailableError('down'))).toMatch(/^The search failed: /);
  });
});

describe('demo agent', () => {
  it('refuses what the real agent refuses', () => {
    expect(weatherProblem({ schema: 1, enabled: 'yes' })).toMatch(/enabled/);
    expect(weatherProblem({ place: { name: '', lat: 0, lon: 0 } })).toMatch(/name/);
    expect(weatherProblem({ place: { name: 'A', lat: 91, lon: 0 } })).toMatch(/lat/);
    expect(weatherProblem({ place: { name: 'A', lat: 0, lon: 181 } })).toMatch(/lon/);
    expect(weatherProblem({ enabled: true, place: { name: 'A', lat: 0, lon: 0 } })).toBeNull();
  });
  it('searches by name, with 400 for short text and 502 for the offline text', () => {
    expect(weatherSearch('o').status).toBe(400);
    expect(weatherSearch(DEMO_OFFLINE_QUERY).status).toBe(502);
    expect((weatherSearch('oslo').body as unknown[]).length).toBe(2);
    expect(weatherSearch('zzzz').body).toEqual([]);
  });
});

describe('WeatherSettings: saving', () => {
  it('loads the off default', async () => {
    const { api } = setup();
    const m = new WeatherSettings(api);
    await m.load();
    expect(m.values).toEqual({ enabled: false, place: null });
  });

  it('saves the switch and keeps the other keys', async () => {
    const { api, puts } = setup();
    const m = new WeatherSettings(api);
    await m.load();
    await m.setEnabled(true);
    expect(puts).toHaveLength(1);
    expect(puts[0]?.ifMatch).toBe('"demo-1"');
    expect(puts[0]?.body).toEqual({ schema: 1, enabled: true });
    expect(m.status).toBe('saved');
    expect(m.values?.enabled).toBe(true);
  });

  it('saves a chosen place and closes the search', async () => {
    const { api, puts } = setup();
    const m = new WeatherSettings(api);
    await m.load();
    m.openSearch();
    await m.choose(OSLO);
    expect(puts[0]?.body.place).toEqual({ name: 'Oslo', lat: 59.91, lon: 10.75 });
    expect(m.values?.place?.name).toBe('Oslo');
    expect(m.choosing).toBe(false);
    expect(m.searchState).toBe('idle');
  });

  it('clears the place and leaves the switch', async () => {
    const { api, puts } = setup();
    const m = new WeatherSettings(api);
    await m.load();
    await m.setEnabled(true);
    await m.choose(OSLO);
    await m.clearPlace();
    expect(puts.at(-1)?.body).toEqual({ schema: 1, enabled: true });
    expect(m.values).toEqual({ enabled: true, place: null });
  });

  it('shows a sentence when the agent refuses, and reloads on a conflict', async () => {
    const refused = setup((n) => (n === 1 ? new Response(JSON.stringify({ error: 'invalid', message: 'no' }), { status: 400 }) : null));
    const a = new WeatherSettings(refused.api);
    await a.load();
    await a.setEnabled(true);
    expect(a.status).toBe('error');
    expect(a.errorText).toMatch(/^Could not save: /);

    const conflict = setup((n) => (n === 1 ? new Response(JSON.stringify({ revision: 'demo-1', data: { schema: 1 } }), { status: 409 }) : null));
    const b = new WeatherSettings(conflict.api);
    await b.load();
    await b.setEnabled(true);
    expect(b.status).toBe('error');
    expect(b.errorText).toMatch(/Another change was saved first/);
    expect(b.values?.enabled).toBe(false);
  });

  it('reports a load error with a reason', async () => {
    const api = new ApiClient(async () => {
      throw new Error('down');
    });
    const m = new WeatherSettings(api);
    await m.load();
    expect(m.loadError).not.toBe('');
    expect(m.values).toBeNull();
  });
});

describe('WeatherSettings: search', () => {
  it('waits for a pause, then searches once with the last text', async () => {
    const { api, searches, fake } = setup();
    const m = new WeatherSettings(api, fake.timers);
    await m.load();
    m.typed('os');
    m.typed('osl');
    m.typed('oslo');
    expect(m.searchState).toBe('waiting');
    expect(fake.count()).toBe(1);
    expect(fake.lastMs()).toBe(DEBOUNCE_MS);
    expect(searches).toEqual([]);
    fake.fire();
    await settle();
    expect(searches).toEqual(['oslo']);
    expect(m.searchState).toBe('done');
    expect(m.hits.map((h) => h.country)).toEqual(['Norway', 'United States']);
  });

  it('does not search for text shorter than 2 characters', async () => {
    const { api, searches, fake } = setup();
    const m = new WeatherSettings(api, fake.timers);
    m.typed('o');
    expect(m.searchState).toBe('short');
    expect(fake.count()).toBe(0);
    await m.search();
    expect(searches).toEqual([]);
    m.typed('  ');
    expect(m.searchState).toBe('idle');
  });

  it('answers no results with an empty list', async () => {
    const { api } = setup();
    const m = new WeatherSettings(api, fakeTimers().timers);
    m.typed('zzzz');
    await m.search();
    expect(m.searchState).toBe('done');
    expect(m.hits).toEqual([]);
  });

  it('shows the upstream error and can search again', async () => {
    const { api } = setup();
    const m = new WeatherSettings(api, fakeTimers().timers);
    m.typed(DEMO_OFFLINE_QUERY);
    await m.search();
    expect(m.searchState).toBe('error');
    expect(m.searchError).toMatch(/Open-Meteo could not be reached/);
    m.typed('oslo');
    await m.search();
    expect(m.searchState).toBe('done');
    expect(m.searchError).toBe('');
  });

  it('ignores an answer for text the owner has since changed', async () => {
    const { api } = setup();
    const m = new WeatherSettings(api, fakeTimers().timers);
    m.typed('oslo');
    const first = m.search();
    m.typed('berlin');
    await first;
    expect(m.searchState).toBe('waiting');
    expect(m.hits).toEqual([]);
  });
});
