import { describe, expect, it } from 'vitest';
import { ApiClient, type FetchFn } from './api';
import { createMockAgent } from './mock';
import { PANEL_THEMES, PanelSettings, readPanelValues, themeChoices } from './panel-settings.svelte';

interface Put {
  url: string;
  ifMatch: string | null;
  body: Record<string, unknown>;
}

function setup(failWith?: () => Response | null) {
  const mock = createMockAgent();
  const puts: Put[] = [];
  const fetchFn: FetchFn = async (input, init) => {
    if (init?.method === 'PUT') {
      const headers = new Headers(init.headers);
      puts.push({ url: input, ifMatch: headers.get('If-Match'), body: JSON.parse(String(init.body)) as Record<string, unknown> });
      const fail = failWith?.();
      if (fail) return fail;
    }
    return mock.fetch(input, init);
  };
  return { mock, puts, api: new ApiClient(fetchFn) };
}

describe('readPanelValues', () => {
  it('uses the agent defaults and the panel fallback for missing keys', () => {
    expect(readPanelValues({})).toEqual({ theme: 'graphite', clock24h: true, units: 'metric', language: 'en' });
  });
  it('reads what the panel reads, with the same imperial spellings', () => {
    expect(readPanelValues({ theme: 'paper', clock24h: false, units: 'US', language: 'de' })).toEqual({
      theme: 'paper',
      clock24h: false,
      units: 'imperial',
      language: 'de'
    });
  });
});

describe('themeChoices', () => {
  it('lists built-in themes, then user themes', () => {
    const c = themeChoices(['dusk'], 'graphite');
    expect(c.map((x) => x.value)).toEqual([...PANEL_THEMES, 'dusk']);
    expect(c.some((x) => x.missing)).toBe(false);
  });
  it('keeps a chosen theme that no longer exists, marked missing', () => {
    expect(themeChoices([], 'gone').at(-1)).toEqual({ value: 'gone', user: true, missing: true });
  });
});

describe('PanelSettings', () => {
  it('loads settings and the names of user themes', async () => {
    const { api } = setup();
    const cur = await api.getConfig('themes');
    await api.putConfig('themes', { schema: 1, themes: [{ name: 'dusk', tokens: {}, css: '' }] }, cur.revision);
    const m = new PanelSettings(api);
    await m.load();
    expect(m.values?.theme).toBe('graphite');
    expect(m.userThemes).toEqual(['dusk']);
  });

  it('saves a change with the loaded revision and keeps the other keys', async () => {
    const { api, puts } = setup();
    const m = new PanelSettings(api);
    await m.load();
    const revision = m.file!.revision;
    await m.set({ theme: 'paper' });
    expect(puts).toHaveLength(1);
    expect(puts[0]!.url).toBe('/api/config/settings');
    expect(puts[0]!.ifMatch).toBe(`"${revision}"`);
    expect(puts[0]!.body).toMatchObject({ schema: 1, onboarded: true, theme: 'paper' });
    expect(m.status).toBe('saved');
    expect(m.file!.revision).not.toBe(revision);
  });

  it('writes each key under the name the agent publishes', async () => {
    const { api, puts } = setup();
    const m = new PanelSettings(api);
    await m.load();
    await m.set({ clock24h: false });
    await m.set({ units: 'imperial' });
    await m.set({ language: 'de' });
    expect(puts.map((p) => p.body)).toEqual([
      expect.objectContaining({ clock24h: false }),
      expect.objectContaining({ clock24h: false, units: 'imperial' }),
      expect.objectContaining({ clock24h: false, units: 'imperial', language: 'de' })
    ]);
    // Each save used the revision the previous one returned.
    expect(new Set(puts.map((p) => p.ifMatch)).size).toBe(3);
  });

  it('on a revision conflict reloads the agent copy and says so', async () => {
    const { api, mock } = setup();
    const m = new PanelSettings(api);
    await m.load();
    // Another editor tab saves first.
    const other = new ApiClient(mock.fetch);
    const cur = await other.getConfig<Record<string, unknown>>('settings');
    await other.putConfig('settings', { ...cur.data, units: 'imperial' }, cur.revision);
    await m.set({ theme: 'black' });
    expect(m.status).toBe('error');
    expect(m.errorText).toMatch(/Another change was saved first/);
    expect(m.values?.units).toBe('imperial');
    expect(m.values?.theme).toBe('graphite');
  });

  it('shows a failed save with its cause and retries on request', async () => {
    let fail = true;
    const { api, puts } = setup(() => (fail ? new Response('{}', { status: 500 }) : null));
    const m = new PanelSettings(api);
    await m.load();
    await m.set({ clock24h: false });
    expect(m.status).toBe('error');
    expect(m.errorText).toContain('500');
    fail = false;
    await m.retry();
    expect(m.status).toBe('saved');
    expect(puts.at(-1)!.body.clock24h).toBe(false);
  });

  it('shows the cause when settings cannot be read', async () => {
    const api = new ApiClient(async () => new Response('{}', { status: 500 }));
    const m = new PanelSettings(api);
    await m.load();
    expect(m.values).toBeNull();
    expect(m.loadError).toContain('500');
  });

  it('keeps the built-in themes when the theme list cannot be read', async () => {
    const mock = createMockAgent();
    const api = new ApiClient(async (input, init) => (input.endsWith('/themes') ? new Response('{}', { status: 500 }) : mock.fetch(input, init)));
    const m = new PanelSettings(api);
    await m.load();
    expect(m.values).not.toBeNull();
    expect(m.userThemes).toEqual([]);
  });
});
