import { describe, expect, it } from 'vitest';
import {
  cleanHost,
  cleanName,
  formatCountdown,
  fractionLeft,
  isValidProfile,
  knownProfiles,
  listenAddresses,
  parseDevice,
  parseDevices,
  parsePairingStart,
  parsePairingStatus,
  parseWifi,
  phaseOf,
  relativeTime,
  remainingMs,
  upsertDevice,
  type PairedDevice,
  type PairingStatus
} from './pairing';
import { encodeQr } from './qr';
import { t } from './i18n';

const device = (over: Record<string, unknown> = {}) => ({
  id: 'd_0a1b2c3d4e5f',
  name: 'Pixel 7',
  kind: 'android',
  created: 1_767_000_000_000,
  lastSeen: 1_767_000_100_000,
  blocked: false,
  layoutProfile: null,
  online: true,
  info: { model: 'Pixel 7', os: '15', app: '0.1.0', locale: 'en-US', extra: 'dropped' },
  ...over
});

const status = (over: Partial<PairingStatus> = {}): PairingStatus => ({
  active: true,
  kind: 'android',
  code: 'ABCD-EFGH',
  expiresInSecs: 200,
  attemptsLeft: 10,
  expired: false,
  result: null,
  ...over
});

describe('formatCountdown', () => {
  it('shows minutes and padded seconds', () => {
    expect(formatCountdown(300_000)).toBe('5:00');
    expect(formatCountdown(272_000)).toBe('4:32');
    expect(formatCountdown(61_000)).toBe('1:01');
    expect(formatCountdown(9_000)).toBe('0:09');
  });
  it('rounds up so 0:00 appears only when the time is gone', () => {
    expect(formatCountdown(1)).toBe('0:01');
    expect(formatCountdown(999)).toBe('0:01');
    expect(formatCountdown(0)).toBe('0:00');
  });
  it('never goes negative', () => {
    expect(formatCountdown(-5000)).toBe('0:00');
  });
});

describe('remainingMs and fractionLeft', () => {
  it('clamps at zero', () => {
    expect(remainingMs(1000, 400)).toBe(600);
    expect(remainingMs(1000, 5000)).toBe(0);
  });
  it('gives the share of the lifetime left, between 0 and 1', () => {
    expect(fractionLeft(300_000, 150_000, 300_000)).toBe(0.5);
    expect(fractionLeft(300_000, 0, 300_000)).toBe(1);
    expect(fractionLeft(300_000, 400_000, 300_000)).toBe(0);
    expect(fractionLeft(300_000, 0, 0)).toBe(0);
  });
});

describe('relativeTime', () => {
  const now = 10_000_000_000;
  it('is null for a device that never connected', () => {
    expect(relativeTime(null, now)).toBeNull();
  });
  it('picks the coarsest unit that fits', () => {
    expect(relativeTime(now - 10_000, now)).toEqual({ key: 'time.now', n: 0 });
    expect(relativeTime(now + 5000, now)).toEqual({ key: 'time.now', n: 0 });
    expect(relativeTime(now - 120_000, now)).toEqual({ key: 'time.minutes', n: 2 });
    expect(relativeTime(now - 3 * 3_600_000, now)).toEqual({ key: 'time.hours', n: 3 });
    expect(relativeTime(now - 2 * 86_400_000, now)).toEqual({ key: 'time.days', n: 2 });
  });
  it('renders through the messages', () => {
    const rel = relativeTime(now - 120_000, now);
    expect(rel && t(rel.key, { n: rel.n })).toBe('2 min ago');
  });
});

describe('phaseOf', () => {
  it('keeps waiting while the code is live', () => {
    expect(phaseOf(status(), 2000, 1000)).toBe('waiting');
  });
  it('a result wins over everything else', () => {
    const claimed = status({ active: false, result: { state: 'claimed', deviceId: 'd_1', name: 'Pixel' } });
    expect(phaseOf(claimed, 2000, 9000)).toBe('claimed');
    expect(phaseOf(status({ active: false, result: { state: 'cancelled' } }), 2000, 1000)).toBe('cancelled');
    expect(phaseOf(status({ active: false, result: { state: 'tooManyAttempts' } }), 2000, 1000)).toBe('tooManyAttempts');
  });
  it('expired comes from the flag, from a finished pairing, or from the countdown', () => {
    expect(phaseOf(status({ expired: true, active: false }), 2000, 1000)).toBe('expired');
    expect(phaseOf(status({ active: false }), 2000, 1000)).toBe('expired');
    expect(phaseOf(status(), 2000, 2000)).toBe('expired');
  });
});

describe('input cleaning', () => {
  it('accepts names of 1 to 40 characters after trimming', () => {
    expect(cleanName('  Kitchen tablet ')).toBe('Kitchen tablet');
    expect(cleanName('   ')).toBeNull();
    expect(cleanName('x'.repeat(40))).not.toBeNull();
    expect(cleanName('x'.repeat(41))).toBeNull();
  });
  it('counts characters, not UTF-16 units', () => {
    expect(cleanName('\u{1F4F1}'.repeat(40))).not.toBeNull();
  });
  it('validates layout profile names like the agent', () => {
    expect(isValidProfile('kitchen')).toBe(true);
    expect(isValidProfile('night_2-b')).toBe(true);
    expect(isValidProfile('Kitchen')).toBe(false);
    expect(isValidProfile('a b')).toBe(false);
    expect(isValidProfile('')).toBe(false);
    expect(isValidProfile('x'.repeat(65))).toBe(false);
  });
  it('accepts host names and addresses, and nothing with a scheme, port or space', () => {
    expect(cleanHost(' My-PC.local ')).toBe('my-pc.local');
    expect(cleanHost('192.168.1.5')).toBe('192.168.1.5');
    expect(cleanHost('https://pc.local')).toBeNull();
    expect(cleanHost('pc.local:47601')).toBeNull();
    expect(cleanHost('my pc')).toBeNull();
    expect(cleanHost('-bad')).toBeNull();
    expect(cleanHost('')).toBeNull();
  });
});

describe('readers', () => {
  it('reads a device and keeps only the public info fields', () => {
    const d = parseDevice(device());
    expect(d?.id).toBe('d_0a1b2c3d4e5f');
    expect(d?.info).toEqual({ model: 'Pixel 7', os: '15', app: '0.1.0', locale: 'en-US' });
    expect(d?.lastSeen).toBe(1_767_000_100_000);
  });
  it('treats a missing lastSeen as null, never 0', () => {
    expect(parseDevice(device({ lastSeen: null }))?.lastSeen).toBeNull();
    expect(parseDevice(device({ lastSeen: undefined }))?.lastSeen).toBeNull();
  });
  it('drops malformed devices and rejects a non-array list', () => {
    expect(parseDevices([device(), { id: 1 }, null, 'x'])?.length).toBe(1);
    expect(parseDevices({})).toBeNull();
    expect(parseDevices(null)).toBeNull();
  });
  it('maps an unknown kind to other', () => {
    expect(parseDevice(device({ kind: 'toaster' }))?.kind).toBe('other');
  });
  it('reads a pairing start for a phone and for a browser', () => {
    const start = parsePairingStart({
      kind: 'android', code: 'ABCD-EFGH', expiresAt: 5, expiresInSecs: 300, attempts: 10, checkCode: 'AB12 CD34',
      fingerprint: 'f'.repeat(64), port: 47601, hosts: ['192.168.1.5'], name: 'MY-PC', qr: 'rustydeck://pair?v=1', link: 'rustydeck://pair?v=1', url: null
    });
    expect(start?.code).toBe('ABCD-EFGH');
    expect(start?.url).toBeNull();
    const browser = parsePairingStart({ kind: 'browser', code: 'ABCD-EFGH', expiresAt: 5, checkCode: 'AB12 CD34', url: 'https://192.168.1.5:47601/panel/' });
    expect(browser?.url).toBe('https://192.168.1.5:47601/panel/');
    expect(parsePairingStart({ kind: 'toaster' })).toBeNull();
    expect(parsePairingStart(null)).toBeNull();
  });
  it('reads every pairing result', () => {
    expect(parsePairingStatus({ active: false, result: { state: 'claimed', deviceId: 'd_1', name: 'Pixel 7' } })?.result).toEqual({
      state: 'claimed', deviceId: 'd_1', name: 'Pixel 7'
    });
    expect(parsePairingStatus({ active: false, result: { state: 'cancelled' } })?.result).toEqual({ state: 'cancelled' });
    expect(parsePairingStatus({ active: false, result: { state: 'tooManyAttempts' } })?.result).toEqual({ state: 'tooManyAttempts' });
    expect(parsePairingStatus({ active: true, result: { state: 'nope' } })?.result).toBeNull();
    expect(parsePairingStatus({})).toBeNull();
  });
  it('reads the Wi-Fi status', () => {
    const wifi = parseWifi({ enabled: true, running: false, port: 47601, fingerprint: 'a', checkCode: 'AB12 CD34', browserPanel: true, hosts: ['h'], allowedHosts: ['x', 3], error: 'busy' });
    expect(wifi).toMatchObject({ enabled: true, running: false, browserPanel: true, allowedHosts: ['x'], error: 'busy' });
    expect(parseWifi({ running: true })).toBeNull();
  });
});

describe('list helpers', () => {
  const a = parseDevice(device())! as PairedDevice;
  it('lists distinct profiles in order', () => {
    const list = [{ ...a, layoutProfile: 'night' }, { ...a, id: 'x', layoutProfile: 'kitchen' }, { ...a, id: 'y', layoutProfile: 'night' }, { ...a, id: 'z' }];
    expect(knownProfiles(list)).toEqual(['kitchen', 'night']);
  });
  it('replaces by id or appends', () => {
    expect(upsertDevice([a], { ...a, name: 'New' })).toEqual([{ ...a, name: 'New' }]);
    expect(upsertDevice([a], { ...a, id: 'other' }).length).toBe(2);
  });
  it('joins addresses with the port', () => {
    expect(listenAddresses(['192.168.1.5', 'pc.local'], 47601)).toBe('192.168.1.5:47601, pc.local:47601');
    expect(listenAddresses(['pc.local'], null)).toBe('pc.local');
  });
});

describe('encodeQr', () => {
  const link = 'rustydeck://pair?v=1&name=MY-PC&fp=' + 'ab'.repeat(32) + '&port=47601&hosts=192.168.1.5&code=ABCDEFGH';
  it('makes a square code with dark modules, and the same one for the same text', async () => {
    const one = await encodeQr(link);
    const two = await encodeQr(link);
    expect(one.size).toBeGreaterThanOrEqual(21);
    expect((one.size - 17) % 4).toBe(0);
    expect(one.path.startsWith('M')).toBe(true);
    expect(one).toEqual(two);
  });
  it('grows with the text', async () => {
    expect((await encodeQr('x'.repeat(300))).size).toBeGreaterThan((await encodeQr('x')).size);
  });
});
