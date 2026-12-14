import { describe, expect, it } from 'vitest';
import { t } from './i18n';
import { NEXT_TEXT, STEP_LABEL, checklist, parseUsbDevices, pickDevice, stepDetail, type UsbDevice } from './usb';

const dev = (over: Partial<UsbDevice> = {}): UsbDevice => ({
  serial: 'PH1',
  model: 'Pixel 7',
  state: 'device',
  linked: false,
  problem: null,
  ...over
});

const statuses = (devices: UsbDevice[]) => checklist(devices).steps.map((s) => s.status);

describe('parseUsbDevices', () => {
  it('reads the hub payload and drops malformed entries', () => {
    const parsed = parseUsbDevices([
      { serial: 'A', model: 'Pixel_7', state: 'device', linked: true, problem: null },
      { serial: '', state: 'device' },
      { state: 'device' },
      null,
      'x',
      { serial: 'B', state: 'unauthorized' }
    ]);
    expect(parsed).toEqual([
      { serial: 'A', model: 'Pixel 7', state: 'device', linked: true, problem: null },
      { serial: 'B', model: null, state: 'unauthorized', linked: false, problem: null }
    ]);
    expect(parseUsbDevices(undefined)).toEqual([]);
    expect(parseUsbDevices({})).toEqual([]);
  });
});

describe('checklist', () => {
  it('with no phone asks to plug one in', () => {
    const c = checklist([]);
    expect(c.device).toBeNull();
    expect(statuses([])).toEqual(['problem', 'blocked', 'blocked', 'blocked']);
    expect(c.steps[0]?.code).toBe('no_phone');
    expect(c.next).toEqual({ kind: 'plug' });
  });

  it('an unauthorized phone is detected but not allowed', () => {
    const c = checklist([dev({ state: 'unauthorized' })]);
    expect(c.steps.map((s) => s.status)).toEqual(['done', 'problem', 'blocked', 'blocked']);
    expect(c.steps[1]?.code).toBe('unauthorized');
    expect(c.next).toEqual({ kind: 'authorize' });
  });

  it('an authorizing phone is in progress, an offline one needs a replug', () => {
    expect(checklist([dev({ state: 'authorizing' })]).next).toEqual({ kind: 'wait', why: 'authorizing' });
    const off = checklist([dev({ state: 'offline' })]);
    expect(off.next).toEqual({ kind: 'replug', state: 'offline' });
    expect(off.steps[1]).toMatchObject({ status: 'problem', code: 'offline' });
  });

  it('app_missing offers the install for that serial', () => {
    const c = checklist([dev({ problem: 'app_missing' })]);
    expect(c.steps.map((s) => s.status)).toEqual(['done', 'done', 'problem', 'blocked']);
    expect(c.steps[2]?.code).toBe('app_missing');
    expect(c.next).toEqual({ kind: 'install', serial: 'PH1' });
  });

  it('bad_reply also offers the install, adb_error waits for the retry', () => {
    expect(checklist([dev({ problem: 'bad_reply' })]).next).toEqual({ kind: 'install', serial: 'PH1' });
    const c = checklist([dev({ problem: 'adb_error' })]);
    expect(c.steps[2]).toMatchObject({ status: 'working', code: 'adb_error' });
    expect(c.next).toEqual({ kind: 'wait', why: 'retrying' });
  });

  it('a ready phone with no problem yet is linking, a linked one is done', () => {
    const c = checklist([dev()]);
    expect(c.steps.map((s) => s.status)).toEqual(['done', 'done', 'done', 'working']);
    expect(c.next).toEqual({ kind: 'wait', why: 'linking' });
    expect(statuses([dev({ linked: true })])).toEqual(['done', 'done', 'done', 'done']);
    expect(checklist([dev({ linked: true })]).next).toEqual({ kind: 'done' });
  });

  it('guides the linked phone first, then a ready one', () => {
    const list = [dev({ serial: 'A', state: 'unauthorized' }), dev({ serial: 'B' }), dev({ serial: 'C', linked: true })];
    expect(pickDevice(list)?.serial).toBe('C');
    expect(pickDevice(list.slice(0, 2))?.serial).toBe('B');
    expect(pickDevice(list.slice(0, 1))?.serial).toBe('A');
  });

  it('has plain text for every step, problem and next action, without em dashes', () => {
    const cases: UsbDevice[][] = [
      [],
      [dev({ state: 'unauthorized' })],
      [dev({ state: 'authorizing' })],
      [dev({ state: 'offline' })],
      [dev({ problem: 'app_missing' })],
      [dev({ problem: 'bad_reply' })],
      [dev({ problem: 'adb_error' })],
      [dev()],
      [dev({ linked: true })]
    ];
    const texts: string[] = [];
    for (const devices of cases) {
      const c = checklist(devices);
      texts.push(t(NEXT_TEXT[c.next.kind], { state: 'x' }));
      for (const s of c.steps) {
        texts.push(t(STEP_LABEL[s.id]));
        const key = stepDetail(s);
        if (s.status === 'blocked') expect(key).toBeNull();
        else expect(key).not.toBeNull();
        if (key) texts.push(t(key));
      }
    }
    expect(texts.every((x) => x.length > 0 && !x.includes('\u2014'))).toBe(true);
  });
});
