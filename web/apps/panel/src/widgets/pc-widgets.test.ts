// Tests of the computer widgets of M6 and M7: audio mixer, microphone, processes, gpu, on-air, pc-apps, power, rules, value, inbox.
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { gone, preloadWidgets, settled, snap } from './harness';
import { answer, cfg, cleanAll, flushSync, show, type } from './ext-test-kit';

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

// [type, options, topic, payload, text that must show live]
const LIVE: Array<[string, Record<string, unknown>, string, unknown, RegExp]> = [
  ['audio-mixer', {}, 'audio.devices', { sessions: [{ id: 's1', name: 'chrome', volume: 40, muted: false }] }, /chrome/],
  ['microphone', {}, 'audio.mic', { available: true, name: 'Desk mic', volume: 70, muted: false }, /Mic is on/],
  ['processes', {}, 'sys.procs', { count: 3, byCpu: [{ name: 'game', cpu: 21.4 }], byMem: [] }, /game/],
  ['gpu', {}, 'sys.gpu', { adapters: [{ name: 'RTX', load: 37, tempC: 52, vramUsedBytes: 1073741824, vramTotalBytes: 8589934592 }] }, /37\s*%/],
  ['on-air', {}, 'sys.privacy', { micInUse: false, cameraInUse: true, micApps: [], cameraApps: ['Zoom'] }, /On air/],
  ['pc-apps', {}, 'sys.apps', { foreground: { name: 'chrome', title: 'Inbox' }, windows: [{ name: 'chrome' }, { name: 'code' }] }, /chrome/],
  ['power', {}, 'sys.power', { onAc: true, hasBattery: false }, /On mains power/],
  ['rules', {}, 'rules.state', { paused: false, rules: [{ id: 'r1', name: 'CPU hot', enabled: true, active: false }] }, /CPU hot/],
  ['approvals', {}, 'approvals', { seq: 1, pending: [] }, /Nothing waiting/]
];

describe.each(LIVE)('%s', (type_, options, topic, payload, live) => {
  it('waits, renders live data and explains an unavailable topic', async () => {
    const w = await show(cfg(type_, options));
    expect(w.state()).toBe('loading');
    snap(w.ws, topic, payload);
    await settled();
    expect(w.state()).toBe('live');
    expect(w.text()).toMatch(live);
  });

  it('says plainly when the computer does not report it', async () => {
    const w = await show(cfg(type_, options));
    gone(w.ws, topic, 'not_supported');
    await settled();
    expect(w.state()).toBe('unavailable');
    expect(w.text()).toContain('is not reported by this computer.');
  });

  it('subscribes to the documented topic', async () => {
    const w = await show(cfg(type_, options));
    expect(JSON.stringify(w.ws.last('sub'))).toContain(`"${topic}"`);
  });
});

describe('audio-mixer', () => {
  const sessions = [
    { id: 's1', name: 'chrome', volume: 40, muted: false, peak: 5 },
    { id: 's2', name: 'spotify', volume: 100, muted: true }
  ];

  it('sends the final slider value of one app and its mute toggle', async () => {
    const w = await show(cfg('audio-mixer'));
    snap(w.ws, 'audio.devices', { sessions });
    await settled();
    const slider = w.q<HTMLInputElement>('input[aria-label="Volume of chrome"]')!;
    expect(slider.value).toBe('40');
    type(slider, '65');
    expect(w.ws.last('act')).toMatchObject({ action: 'audio.session.set', args: { id: 's1', value: 65 } });
    w.q('button[aria-label="Mute chrome"]')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'audio.session.mute', args: { id: 's1', value: true } });
    w.q('button[aria-label="Unmute spotify"]')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'audio.session.mute', args: { id: 's2', value: false } });
  });

  it('shows the failure in words', async () => {
    const w = await show(cfg('audio-mixer'));
    snap(w.ws, 'audio.devices', { sessions });
    await settled();
    w.q('button[aria-label="Mute chrome"]')!.click();
    flushSync();
    answer(w.ws, { ok: false, error: { code: 'not_available', message: 'That app closed.' } });
    await settled();
    expect(w.text()).toContain('Could not change the volume. That app closed.');
  });

  it('says when no app plays sound', async () => {
    const w = await show(cfg('audio-mixer'));
    snap(w.ws, 'audio.devices', { sessions: [] });
    await settled();
    expect(w.text()).toContain('No app is playing sound.');
  });

  it('switches the default output only on the second tap, because it is a visible change', async () => {
    const w = await show(cfg('audio-mixer', { view: 'devices' }));
    snap(w.ws, 'audio.devices', { outputs: [{ id: 'd1', name: 'Speakers', default: true }, { id: 'd2', name: 'Headset', default: false }] });
    await settled();
    expect(w.q('button[aria-pressed="true"]')!.textContent).toBe('Speakers');
    const headset = w.all<HTMLButtonElement>('button').find((b) => b.textContent === 'Headset')!;
    const before = w.ws.sent.filter((m) => m.t === 'act').length;
    headset.click();
    flushSync();
    expect(w.ws.sent.filter((m) => m.t === 'act')).toHaveLength(before);
    expect(headset.textContent).toBe('Tap again to use Headset');
    headset.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'audio.default.set', args: { id: 'd2' } });
  });
});

describe('microphone', () => {
  it('toggles mute and sends the final level', async () => {
    const w = await show(cfg('microphone'));
    snap(w.ws, 'audio.mic', { available: true, name: 'Desk mic', volume: 70, muted: false });
    await settled();
    w.q('button.big')!.click();
    flushSync();
    expect(w.ws.last('act')).toMatchObject({ action: 'mic.mute', args: { value: true } });
    type(w.q<HTMLInputElement>('input[type="range"]')!, '35');
    expect(w.ws.last('act')).toMatchObject({ action: 'mic.set', args: { value: 35 } });
  });

  it('shows the muted state and says "No data" without a device, never zero', async () => {
    const w = await show(cfg('microphone'));
    snap(w.ws, 'audio.mic', { available: true, volume: 70, muted: true });
    await settled();
    expect(w.text()).toContain('Mic is muted');
    expect(w.q('button.big')!.getAttribute('aria-pressed')).toBe('true');
    snap(w.ws, 'audio.mic', { available: false, id: null, name: null, volume: null, muted: null });
    await settled();
    expect(w.text()).toContain('No data');
    expect(w.q<HTMLInputElement>('input[type="range"]')!.disabled).toBe(true);
  });
});

describe('processes', () => {
  const procs = { byCpu: [{ name: 'game', cpu: 21.4, memBytes: 100 }, { name: 'idle', cpu: null }], byMem: [{ name: 'chrome', memBytes: 987654321 }] };

  it('lists by CPU and shows "No data" for a first reading without a value', async () => {
    const w = await show(cfg('processes'));
    snap(w.ws, 'sys.procs', procs);
    await settled();
    expect(w.text()).toContain('Top by CPU');
    expect(w.text()).toMatch(/game\s*21\s*%/);
    expect(w.text()).toMatch(/idle\s*No data/);
  });

  it('lists by memory on request and respects the count', async () => {
    const w = await show(cfg('processes', { sort: 'memory' }));
    snap(w.ws, 'sys.procs', procs);
    await settled();
    expect(w.text()).toContain('Top by memory');
    expect(w.text()).toMatch(/chrome\s*[\d.]+\s*MB/);
    const one = await show(cfg('processes', { count: 1 }));
    snap(one.ws, 'sys.procs', procs);
    await settled();
    expect(one.all('li')).toHaveLength(1);
  });

  it('says so when the first reading has no rows yet', async () => {
    const w = await show(cfg('processes'));
    snap(w.ws, 'sys.procs', { count: 0, byCpu: [], byMem: [] });
    await settled();
    expect(w.text()).toContain('No process list yet.');
  });
});

describe('gpu', () => {
  it('shows load, temperature and memory, and "No data" for missing values', async () => {
    const w = await show(cfg('gpu'));
    snap(w.ws, 'sys.gpu', { adapters: [{ name: 'RTX 3070', load: 37, tempC: 52, vramUsedBytes: 1073741824, vramTotalBytes: 8589934592 }] });
    await settled();
    expect(w.text()).toContain('RTX 3070');
    expect(w.text()).toMatch(/37\s*%/);
    expect(w.q('[role="img"]')!.getAttribute('aria-label')).toBe('Graphics memory 13 % used');
    snap(w.ws, 'sys.gpu', { adapters: [{ name: 'RTX 3070', load: null, tempC: null, vramUsedBytes: null }] });
    await settled();
    expect(w.text()).toContain('No data');
    expect(w.text()).not.toMatch(/0\s*%/);
  });
});

describe('on-air', () => {
  it('says live and asks for attention while the camera is in use, naming the app', async () => {
    const w = await show(cfg('on-air'));
    snap(w.ws, 'sys.privacy', { micInUse: false, cameraInUse: true, micApps: [], cameraApps: ['Zoom'] });
    await settled();
    expect(w.text()).toContain('On air');
    expect(w.text()).toContain('Camera Zoom');
    expect(w.q('[data-live]')!.getAttribute('data-live')).toBe('true');
    expect(w.deps.attention).toHaveBeenCalledWith('on-air-1', true);
  });

  it('says quiet when both are off, and "No data" when Windows gives no answer', async () => {
    const w = await show(cfg('on-air'));
    snap(w.ws, 'sys.privacy', { micInUse: false, cameraInUse: false });
    await settled();
    expect(w.text()).toContain('Quiet');
    snap(w.ws, 'sys.privacy', { micInUse: null, cameraInUse: null });
    await settled();
    expect(w.text()).toContain('No data');
    expect(w.text()).not.toContain('Quiet');
  });
});

describe('pc-apps', () => {
  it('shows the app in front and each open program once', async () => {
    const w = await show(cfg('pc-apps'));
    snap(w.ws, 'sys.apps', { foreground: { name: 'code', title: 'main.rs' }, windows: [{ name: 'chrome' }, { name: 'chrome' }, { name: 'code' }] });
    await settled();
    expect(w.text()).toContain('main.rs');
    const chips = w.all('.chip').map((c) => c.textContent);
    expect(chips).toEqual(['chrome', 'code']);
    expect(w.q('.chip[data-on="true"]')!.textContent).toBe('code');
  });

  it('says so when nothing is in front, and shows window titles as text', async () => {
    const w = await show(cfg('pc-apps'));
    snap(w.ws, 'sys.apps', { foreground: null, windows: [{ name: '<img src=x onerror=alert(1)>' }] });
    await settled();
    expect(w.text()).toContain('No app in front');
    expect(w.target.querySelector('img')).toBeNull();
  });
});

describe('power', () => {
  it('shows the battery level with a bar and its state', async () => {
    const w = await show(cfg('power'));
    snap(w.ws, 'sys.power', { onAc: false, hasBattery: true, batteryPercent: 64, charging: false, batterySaver: true, secondsLeft: 5400 });
    await settled();
    expect(w.text()).toMatch(/64\s*%/);
    expect(w.text()).toContain('On battery');
    expect(w.text()).toContain('Battery saver');
    expect(w.q('[role="img"]')!.getAttribute('aria-label')).toBe('Battery at 64 %');
  });

  it('shows "No data" when the power source is unknown', async () => {
    const w = await show(cfg('power'));
    snap(w.ws, 'sys.power', { onAc: null, hasBattery: false });
    await settled();
    expect(w.text()).toContain('No data');
  });
});

describe('rules', () => {
  it('lists rules with their state, last run and a failed action', async () => {
    const w = await show(cfg('rules'));
    snap(w.ws, 'rules.state', {
      paused: true,
      pausedUntil: 1_700_000_600_000,
      rules: [
        { id: 'r1', name: 'CPU hot', enabled: true, active: true, sentence: 'When the CPU is above 90 %', lastFiredMs: 1_699_999_940_000 },
        { id: 'r2', name: 'Night', enabled: false },
        { id: 'r3', name: 'Wait', enabled: true, pending: true }
      ],
      errors: { r1: 'plugin offline' }
    });
    await settled();
    expect(w.text()).toContain('Paused until');
    expect(w.text()).toContain('CPU hot');
    expect(w.text()).toContain('Active');
    expect(w.text()).toContain('Off');
    expect(w.text()).toContain('Waiting for the delay');
    expect(w.text()).toContain('Last action failed: plugin offline');
    expect(w.text()).toContain('Last fired 1 min ago');
  });

  it('says so when there are no rules', async () => {
    const w = await show(cfg('rules'));
    snap(w.ws, 'rules.state', { paused: false, rules: [] });
    await settled();
    expect(w.text()).toContain('No rules yet.');
  });
});

describe('value (push)', () => {
  const at = (options: Record<string, unknown> = { key: 'k' }) => show(cfg('value', options));

  it('shows booleans and lists in words, and an object as "No data"', async () => {
    const w = await at();
    snap(w.ws, 'push.k', { value: true });
    await settled();
    expect(w.text()).toContain('On');
    snap(w.ws, 'push.k', { value: [1, 'a', { x: 1 }] });
    await settled();
    expect(w.text()).toContain('1, a');
    snap(w.ws, 'push.k', { value: { a: 1 } });
    await settled();
    expect(w.text()).toContain('No data');
  });

  it('maps the error level to the critical look and shows progress and lines', async () => {
    const w = await at();
    snap(w.ws, 'push.k', { value: 3, level: 'error', progress: 40, items: ['one', { text: 'two', done: true }], sub: 'building' });
    await settled();
    expect(w.q('[data-level]')!.getAttribute('data-level')).toBe('crit');
    expect(w.q('[role="progressbar"]')!.getAttribute('aria-valuenow')).toBe('40');
    expect(w.all('.lines li').map((l) => l.textContent)).toEqual(['one', 'two']);
    expect(w.text()).toContain('building');
  });

  it('says a value expired instead of showing zero', async () => {
    const w = await at();
    snap(w.ws, 'push.k', { value: null, expired: true, updatedMs: 1_699_999_940_000 });
    await settled();
    expect(w.text()).toContain('No data');
    expect(w.text()).toContain('No longer updated: Updated 1 min ago');
  });

  it('shows pushed text as text', async () => {
    const w = await at();
    snap(w.ws, 'push.k', { value: '<b>x</b>', title: '<i>t</i>' });
    await settled();
    expect(w.target.querySelector('b, i')).toBeNull();
    expect(w.text()).toContain('<b>x</b>');
  });
});

describe('inbox', () => {
  it('shows the count, maps error to critical and jumps to the page of a notification', async () => {
    const w = await show(cfg('inbox'));
    let went = '';
    w.deps.goto = (p) => (went = p);
    snap(w.ws, 'inbox', {
      count: 2,
      items: [
        { id: 'n2', ts: 1_699_999_990_000, title: 'Disk full', text: 'C: is at 99 %', level: 'error', page: 'system' },
        { id: 'n1', ts: 1_699_999_900_000, title: 'Done', level: 'ok' }
      ]
    });
    await settled();
    expect(w.text()).toContain('Inbox (2)');
    expect(w.q('[data-level="crit"]')).not.toBeNull();
    expect(w.text()).toContain('Needs you');
    w.q('button[aria-label="Open page system"]')!.click();
    flushSync();
    expect(went).toBe('system');
    expect(w.all('button[aria-label^="Open page"]')).toHaveLength(1);
  });
});
