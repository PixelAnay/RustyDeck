import { describe, expect, it } from 'vitest';
import { ApiClient, type FetchFn, type Versioned } from './api';
import { loadAppearance, saveAppearance } from './automation-api';
import type { AppearanceFile } from './appearance';
import { createMockAgent } from './mock';
import { SectionSaver, type SaveState } from './section-saver';

function setup() {
  const mock = createMockAgent();
  const puts: { ifMatch: string | null; body: AppearanceFile }[] = [];
  const fetchFn: FetchFn = async (input, init) => {
    if (init?.method === 'PUT') puts.push({ ifMatch: new Headers(init.headers).get('If-Match'), body: JSON.parse(String(init.body)) as AppearanceFile });
    return mock.fetch(input, init);
  };
  const api = new ApiClient(fetchFn);
  let file: Versioned<AppearanceFile> | null = null;
  let state: SaveState = 'saved';
  let text = '';
  const saver = new SectionSaver<AppearanceFile>({
    current: () => file,
    replace: (n) => (file = n),
    put: (d, r) => saveAppearance(api, d, r),
    reload: async () => {
      file = await loadAppearance(api);
    },
    status: (s, e) => {
      state = s;
      text = e;
    }
  });
  return {
    mock,
    api,
    puts,
    saver,
    load: async () => (file = await loadAppearance(api)),
    edit: (patch: Partial<AppearanceFile['profile']>) => {
      file = { ...file!, data: { ...file!.data, profile: { ...file!.data.profile, ...patch } } };
    },
    file: () => file!,
    state: () => state,
    text: () => text
  };
}

describe('SectionSaver with the appearance section', () => {
  it('sends the edited section with If-Match and ends saved', async () => {
    const s = setup();
    await s.load();
    const rev = s.file().revision;
    s.edit({ scale: 120, surface: 'flat' });
    await s.saver.changed();
    expect(s.puts).toHaveLength(1);
    expect(s.puts[0]!.ifMatch).toBe(`"${rev}"`);
    expect(s.puts[0]!.body.profile).toEqual({ scale: 120, surface: 'flat' });
    expect(s.state()).toBe('saved');
    expect((await loadAppearance(s.api)).data.profile).toEqual({ scale: 120, surface: 'flat' });
  });

  it('does not lose an edit made while a save is in flight', async () => {
    const s = setup();
    await s.load();
    s.edit({ radius: 4 });
    const first = s.saver.changed();
    s.edit({ radius: 12 });
    const second = s.saver.changed();
    await Promise.all([first, second]);
    expect(s.puts).toHaveLength(2);
    expect(s.puts[1]!.body.profile.radius).toBe(12);
    expect(s.file().data.profile.radius).toBe(12);
    expect(s.state()).toBe('saved');
    expect((await loadAppearance(s.api)).data.profile.radius).toBe(12);
  });

  it('reports a conflict and reloads the agent copy', async () => {
    const s = setup();
    await s.load();
    const cur = await loadAppearance(s.api);
    await saveAppearance(s.api, { ...cur.data, profile: { gap: 3 } }, cur.revision);
    s.edit({ scale: 90 });
    await s.saver.changed();
    expect(s.state()).toBe('error');
    expect(s.text()).toMatch(/Another change was saved first/);
    expect(s.file().data.profile).toEqual({ gap: 3 });
  });
});
