// Tests of the M10 integration widgets (home-assistant, mqtt, obs, github, calendar, feeds) and their pure helpers.
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { gone, preloadWidgets, settled, snap } from './harness';
import { answer, cfg, cleanAll, flushSync, show } from './ext-test-kit';
import { githubRows, localDate, toRow, upcomingEvents } from './integrations';

beforeAll(preloadWidgets, 60_000);
afterEach(() => {
  cleanAll();
  vi.useRealTimers();
});

const NOW = 1_700_000_000_000;
const iso = (ms: number): string => new Date(ms).toISOString();
/** A local calendar date as the agent sends it for all-day events. */
const ymd = (d: Date): string => `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;

describe.each([
  ['home-assistant', {}, 'ha.entities', { ok: true, entities: [{ id: 'light.desk', name: 'Desk lamp', domain: 'light', state: 'on', on: true, can_toggle: true }] }, /Desk lamp/],
  ['mqtt', { topics: 'Temp=sensors/temp' }, 'mqtt.values', { connected: true, values: { 'sensors/temp': '21.5' } }, /21\.5/],
  ['obs', {}, 'obs.state', { connected: true, scenes: ['Game'], current_scene: 'Game' }, /Game/],
  ['github', {}, 'github.state', { ok: true, review_requests: [{ repo: 'o/r', number: 42, title: 'Fix it', author: 'ann' }] }, /Fix it/],
  ['calendar', {}, 'calendar.agenda', { ok: true, days: [{ date: '2023-11-14', events: [{ uid: 'a', title: 'Standup', all_day: false, start: iso(Date.now() + 3 * 3600_000), end: iso(Date.now() + 4 * 3600_000) }] }] }, /Standup/],
  ['feeds', {}, 'feeds.items', { ok: true, feeds: [{ id: 'f', title: 'Blog' }], items: [{ feed: 'f', title: 'First post', published: iso(NOW - 120_000) }] }, /First post/]
] as Array<[string, Record<string, unknown>, string, unknown, RegExp]>)('%s', (type, options, topic, payload, live) => {
  it('subscribes to its topic, renders live data and explains a missing setup', async () => {
    const w = await show(cfg(type, options));
    expect(JSON.stringify(w.ws.last('sub'))).toContain(`"${topic}"`);
    expect(w.state()).toBe('loading');
    snap(w.ws, topic, payload);
    await settled();
    expect(w.state()).toBe('live');
    expect(w.text()).toMatch(live);
    gone(w.ws, topic, 'needs_setup');
    await settled();
    expect(w.state()).toBe('needs-setup');
  });
});

describe('home-assistant', () => {
  const entities = [
    { id: 'light.desk', name: 'Desk lamp', domain: 'light', state: 'on', on: true, unit: null, can_toggle: true },
    { id: 'sensor.room_temp', name: 'Room', domain: 'sensor', state: '21.5', on: null, unit: 'C', can_toggle: false },
    { id: 'switch.gone', name: 'Heater', domain: 'switch', state: 'unavailable', on: null, can_toggle: true }
  ];

  it('toggles an entity with the id the agent listed, and shows sensors as text', async () => {
    const w = await show(cfg('home-assistant'));
    snap(w.ws, 'ha.entities', { ok: true, entities });
    await settled();
    const lamp = w.q('button[aria-label="Toggle Desk lamp"]')!;
    expect(lamp.getAttribute('aria-pressed')).toBe('true');
    expect(lamp.textContent).toBe('On');
    lamp.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'ha.toggle', args: { entity_id: 'light.desk', mode: 'toggle' } });
    expect(w.text()).toContain('21.5 C');
    expect(w.text()).toContain('Unavailable');
    expect(w.q('button[aria-label="Toggle Heater"]')).toBeNull();
  });

  it('shows a refusal in words and narrows the list by option', async () => {
    const w = await show(cfg('home-assistant', { entities: 'sensor.room_temp' }));
    snap(w.ws, 'ha.entities', { ok: true, entities });
    await settled();
    expect(w.all('li')).toHaveLength(1);
    const lamp = await show(cfg('home-assistant'));
    snap(lamp.ws, 'ha.entities', { ok: true, entities });
    await settled();
    lamp.q('button[aria-label="Toggle Desk lamp"]')!.click();
    flushSync();
    answer(lamp.ws, { ok: false, error: { code: 'not_available', message: 'Home Assistant is not reachable.' } });
    await settled();
    expect(lamp.text()).toContain('Could not switch it. Home Assistant is not reachable.');
  });

  it('shows the error the agent reports', async () => {
    const w = await show(cfg('home-assistant'));
    snap(w.ws, 'ha.entities', { ok: false, error: 'Home Assistant answered 401.', entities: [] });
    await settled();
    expect(w.text()).toContain('Home Assistant answered 401.');
  });
});

describe('mqtt', () => {
  it('shows the last value per topic and "No data" for a topic without one', async () => {
    const w = await show(cfg('mqtt', { topics: 'Temp=sensors/temp\nhome/door\nMissing=a/b' }));
    snap(w.ws, 'mqtt.values', { connected: true, values: { 'sensors/temp': '21.5', 'home/door': 'open' } });
    await settled();
    const rows = w.all('li').map((l) => l.textContent);
    expect(rows[0]).toMatch(/Temp\s*21\.5/);
    expect(rows[1]).toMatch(/home\/door\s*open/);
    expect(rows[2]).toMatch(/Missing\s*No data/);
  });

  it('sends only the id of a configured publish entry', async () => {
    const w = await show(cfg('mqtt', { publish: 'Lamp=lamp' }));
    snap(w.ws, 'mqtt.values', { connected: true, values: {} });
    await settled();
    const b = w.all('button').find((x) => x.textContent === 'Lamp')!;
    b.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'mqtt.publish', args: { id: 'lamp' } });
    answer(w.ws, { ok: false, error: { code: 'not_available', message: 'No connection.' } });
    await settled();
    expect(w.text()).toContain('Could not send. No connection.');
  });

  it('needs setup without topics or buttons, and says when the broker is down', async () => {
    const w = await show(cfg('mqtt'));
    snap(w.ws, 'mqtt.values', { connected: false, error: 'Connection refused', values: {} });
    await settled();
    expect(w.text()).toContain('Add MQTT topics, one per line.');
    const d = await show(cfg('mqtt', { topics: 'a' }));
    snap(d.ws, 'mqtt.values', { connected: false, error: 'Connection refused', values: {} });
    await settled();
    expect(d.text()).toContain('Connection refused');
  });
});

describe('obs', () => {
  const state = { connected: true, scenes: ['Game', 'Chat'], current_scene: 'Game', recording: false, record_paused: false, streaming: false };

  it('switches scene and toggles recording with the agent arguments', async () => {
    const w = await show(cfg('obs'));
    snap(w.ws, 'obs.state', state);
    await settled();
    expect(w.q('button[title="Game"]')!.getAttribute('aria-pressed')).toBe('true');
    w.q('button[title="Chat"]')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'obs.setScene', args: { scene: 'Chat' } });
    w.all('button').find((b) => b.textContent === 'Record')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'obs.record', args: { mode: 'toggle' } });
  });

  it('asks for a hold before going live, and stops with one tap', async () => {
    const w = await show(cfg('obs'));
    snap(w.ws, 'obs.state', state);
    await settled();
    const before = w.ws.sent.filter((m) => m.t === 'act').length;
    const go = w.q('button.hold')!;
    expect(go.textContent?.trim()).toBe('Hold to go live');
    go.dispatchEvent(new Event('pointerdown', { bubbles: true }));
    flushSync();
    go.dispatchEvent(new Event('pointerup', { bubbles: true }));
    flushSync();
    expect(w.ws.sent.filter((m) => m.t === 'act')).toHaveLength(before);
    snap(w.ws, 'obs.state', { ...state, streaming: true, recording: true, record_paused: true });
    await settled();
    expect(w.text()).toContain('Live');
    expect(w.text()).toContain('Recording paused');
    expect(w.deps.attention).toHaveBeenCalledWith('obs-1', true);
    w.all('button').find((b) => b.textContent === 'Stop stream')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'obs.stream', args: { mode: 'stop' } });
  });

  it('says OBS is not running with the reason from the agent', async () => {
    const w = await show(cfg('obs'));
    snap(w.ws, 'obs.state', { connected: false, error: 'Connection refused', scenes: [], current_scene: null, recording: null, streaming: null });
    await settled();
    expect(w.text()).toContain('Connection refused');
    expect(w.all('button')).toHaveLength(0);
  });
});

describe('github', () => {
  const state = {
    ok: true,
    review_requests: [{ repo: 'o/r', number: 42, title: 'Fix it', author: 'ann', updated: iso(NOW - 3600_000) }],
    my_prs: [{ repo: 'o/r', number: 7, title: 'My change', draft: true }],
    ci: [
      { repo: 'o/r', workflow: 'CI', branch: 'main', state: 'passing' },
      { repo: 'o/r', workflow: 'Deploy', branch: 'main', state: 'failing' }
    ]
  };

  it('puts failing builds first and asks for attention only for them', async () => {
    const w = await show(cfg('github', {}, { x: 0, y: 0, w: 6, h: 6 }));
    snap(w.ws, 'github.state', state);
    await settled();
    const names = w.all('li .name').map((n) => n.textContent);
    expect(names).toEqual(['Deploy (main): failing', 'Fix it', 'My change', 'CI (main): passing']);
    expect(w.text()).toContain('Review - o/r#42 - ann');
    expect(w.text()).toContain('Your PR - o/r#7 - draft');
    expect(w.deps.attention).toHaveBeenCalledWith('github-1', true);
    snap(w.ws, 'github.state', { ...state, ci: [{ repo: 'o/r', workflow: 'CI', branch: 'main', state: 'passing' }] });
    await settled();
    expect(w.deps.attention).toHaveBeenLastCalledWith('github-1', false);
  });

  it('shows the error when nothing could be read, and the partial error otherwise', async () => {
    const w = await show(cfg('github'));
    snap(w.ws, 'github.state', { ok: false, error: 'gh is not logged in: run `gh auth login`' });
    await settled();
    expect(w.text()).toContain('gh is not logged in');
    snap(w.ws, 'github.state', { ...state, error: 'o/other: not found' });
    await settled();
    expect(w.text()).toContain('o/other: not found');
  });

  it('shows titles as text and has no links', async () => {
    const w = await show(cfg('github'));
    snap(w.ws, 'github.state', { ok: true, review_requests: [{ repo: 'o/r', number: 1, title: '<a href="javascript:x">x</a>', url: 'javascript:alert(1)' }] });
    await settled();
    expect(w.target.querySelector('a')).toBeNull();
  });
});

describe('calendar', () => {
  it('lists events with a time, minutes left and all-day marks, and lights the dot before the start', async () => {
    const w = await show(cfg('calendar', { soonMin: 10 }, { x: 0, y: 0, w: 6, h: 6 }));
    snap(w.ws, 'calendar.agenda', {
      ok: true,
      days: [
        {
          date: '2023-11-14',
          events: [
            { uid: 'h', title: 'Holiday', all_day: true, start: ymd(new Date()), end: ymd(new Date(Date.now() + 86_400_000 * 1.5)) },
            { uid: 's', title: 'Standup', location: 'Room 4', all_day: false, start: iso(Date.now() + 5 * 60_000), end: iso(Date.now() + 35 * 60_000) },
            { uid: 'o', title: 'Over', all_day: false, start: iso(Date.now() - 7200_000), end: iso(Date.now() - 3600_000) }
          ]
        }
      ]
    });
    await settled();
    expect(w.text()).toContain('Holiday');
    expect(w.text()).toContain('Room 4');
    expect(w.text()).toContain('in 5 min');
    expect(w.text()).not.toContain('Over');
    expect(w.deps.attention).toHaveBeenCalledWith('calendar-1', true);
  });

  it('says so when there are no events, or shows the error', async () => {
    const w = await show(cfg('calendar'));
    snap(w.ws, 'calendar.agenda', { ok: true, days: [], next_up: null });
    await settled();
    expect(w.text()).toContain('No upcoming events.');
    snap(w.ws, 'calendar.agenda', { ok: false, error: 'The calendar could not be downloaded.', days: [] });
    await settled();
    expect(w.text()).toContain('The calendar could not be downloaded.');
  });

  describe('agenda helpers', () => {
    it('reads all-day dates as local days and timed events as instants', () => {
      expect(localDate('2026-01-10')).toBe(new Date(2026, 0, 10).getTime());
      expect(localDate('nonsense')).toBeNaN();
      const day = toRow({ uid: 'a', title: 'T', all_day: true, start: '2026-01-10', end: '2026-01-12' })!;
      expect(day.end - day.start).toBe(new Date(2026, 0, 12).getTime() - new Date(2026, 0, 10).getTime());
      const timed = toRow({ uid: 'b', title: 'T', start: '2026-01-06T08:00:00Z', end: '2026-01-06T08:30:00Z' })!;
      expect(timed.end - timed.start).toBe(30 * 60_000);
      expect(toRow({ uid: 'c', title: 'T', start: 'bad' })).toBeNull();
    });

    it('keeps events that are running or ahead, drops finished ones and duplicates', () => {
      const row = (uid: string, s: number, e: number) => ({ uid, title: uid, all_day: false, start: iso(s), end: iso(e) });
      const agenda = { days: [{ date: 'd', events: [row('past', NOW - 2000, NOW - 1000), row('now', NOW - 1000, NOW + 1000), row('next', NOW + 1000, NOW + 2000), row('next', NOW + 1000, NOW + 2000)] }] };
      expect(upcomingEvents(agenda, NOW).map((r) => r.uid)).toEqual(['now', 'next']);
      expect(upcomingEvents(null, NOW)).toEqual([]);
      expect(upcomingEvents({ days: 'x' as never }, NOW)).toEqual([]);
    });
  });
});

describe('feeds', () => {
  it('lists the items with their feed name and age, in the order the agent sent', async () => {
    const w = await show(cfg('feeds'));
    snap(w.ws, 'feeds.items', {
      ok: true,
      feeds: [{ id: 'f1', title: 'Blog', ok: true }, { id: 'f2', title: 'News', ok: false, error: 'timeout' }],
      items: [
        { feed: 'f1', title: 'First post', published: iso(NOW - 120_000) },
        { feed: 'f2', title: 'Undated', published: null }
      ]
    });
    await settled();
    expect(w.all('li .name').map((n) => n.textContent)).toEqual(['First post', 'Undated']);
    expect(w.text()).toContain('Blog');
    expect(w.text()).toContain('1 feeds could not be loaded.');
  });

  it('shows titles as text and never a link', async () => {
    const w = await show(cfg('feeds'));
    snap(w.ws, 'feeds.items', { ok: true, items: [{ title: '<img src=x onerror=alert(1)>', link: 'https://example.com/a' }] });
    await settled();
    expect(w.target.querySelector('img, a')).toBeNull();
    expect(w.text()).toContain('<img src=x onerror=alert(1)>');
  });

  it('says so when empty', async () => {
    const w = await show(cfg('feeds'));
    snap(w.ws, 'feeds.items', { ok: true, feeds: [], items: [] });
    await settled();
    expect(w.text()).toContain('No feed items yet.');
  });
});

describe('github rows helper', () => {
  it('maps CI states to levels and survives missing lists', () => {
    expect(githubRows(null)).toEqual([]);
    const rows = githubRows({ ci: [{ repo: 'a/b', workflow: 'CI', state: 'running' }, { repo: 'a/b', workflow: 'X', state: 'cancelled' }] });
    expect(rows.map((r) => r.level)).toEqual(['warn', 'info']);
  });
});

