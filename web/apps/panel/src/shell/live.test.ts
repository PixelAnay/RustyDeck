// Notifications, events and the PC lock state on the panel side: the pure helpers, the live listener on a real session, and the stores.
import { afterEach, describe, expect, it, vi } from 'vitest';
import { flushSync } from 'svelte';
import { createSeqGate, toNotice, vibratePattern } from './notify';
import { playTone, resetSound, TONES } from './sound';
import { lockedOf, parseCare, phoneOf, type Phone } from './phone';
import { startLive } from './live';
import { createPageCard, createToasts, MAX_TOASTS } from './overlays';
import { makeDeps, snap } from '../widgets/harness';

afterEach(() => {
  vi.useRealTimers();
  resetSound();
});

describe('vibratePattern', () => {
  it('maps the presets', () => {
    expect(vibratePattern('short')).toEqual([60]);
    expect(vibratePattern('double')).toEqual([80, 80, 80]);
    expect(vibratePattern('long')).toEqual([400]);
    const sos = vibratePattern('sos')!;
    expect(sos.length).toBeLessThanOrEqual(20);
    expect(sos.reduce((a, b) => a + b, 0)).toBeLessThanOrEqual(5000);
    expect(vibratePattern('none')).toBeNull();
    expect(vibratePattern('nonsense')).toBeNull();
  });

  it('keeps a list within the bridge limits', () => {
    expect(vibratePattern([200, 100, 200])).toEqual([200, 100, 200]);
    expect(vibratePattern([9999, -5, 'x', NaN, 50] as unknown[])).toEqual([2000, 0, 50]);
    expect(vibratePattern(Array(30).fill(100))).toHaveLength(20);
    expect(vibratePattern([2000, 2000, 2000])).toEqual([2000, 2000]);
    expect(vibratePattern([0, 0])).toBeNull();
    expect(vibratePattern([])).toBeNull();
    expect(vibratePattern({})).toBeNull();
  });
});

describe('toNotice', () => {
  it('normalises a full body', () => {
    const n = toNotice({ title: 'Build', text: 'done', level: 'error', sound: 'chime', vibrate: 'short', seconds: 9, wake: true, page: 'ci' }, 'Notification')!;
    expect(n).toEqual({ title: 'Build', text: 'done', kind: 'crit', seconds: 9, wake: true, page: 'ci', sound: 'chime', vibrate: [60] });
  });

  it('uses defaults, clamps seconds and drops bad fields', () => {
    const n = toNotice({ level: 'loud', seconds: 5000, wake: 'yes', sound: 'none', page: '', text: 5 }, 'Notification')!;
    expect(n).toMatchObject({ title: 'Notification', text: '', kind: 'info', seconds: 120, wake: false, page: null, sound: null, vibrate: null });
    expect(toNotice({ seconds: 0 }, 'x')!.seconds).toBe(1);
    expect(toNotice({ seconds: NaN }, 'x')!.seconds).toBe(5);
    expect(toNotice('text', 'x')).toBeNull();
    expect(toNotice(null, 'x')).toBeNull();
    expect(toNotice([], 'x')).toBeNull();
  });

  it('cuts long text', () => {
    const n = toNotice({ title: 'a'.repeat(500), text: 'b'.repeat(900) }, 'x')!;
    expect(n.title).toHaveLength(120);
    expect(n.text).toHaveLength(500);
  });
});

describe('seq gate', () => {
  const item = (seq: number) => ({ seq, kind: 'notify', data: {} });

  it('treats the first value as history and hands out only newer items, oldest first', () => {
    const g = createSeqGate();
    expect(g.fresh({ seq: 41, items: [item(40), item(41)] })).toEqual([]);
    expect(g.fresh({ seq: 41, items: [item(40), item(41)] })).toEqual([]);
    expect(g.fresh({ seq: 43, items: [item(43), item(42), item(41)] }).map((i) => i.seq)).toEqual([42, 43]);
    expect(g.fresh({ seq: 43, items: [item(43)] })).toEqual([]);
  });

  it('starts over when the agent restarted and counts from 1 again', () => {
    const g = createSeqGate();
    g.fresh({ seq: 50, items: [item(50)] });
    expect(g.fresh({ seq: 2, items: [item(1), item(2)] })).toEqual([]);
    expect(g.fresh({ seq: 3, items: [item(3)] }).map((i) => i.seq)).toEqual([3]);
  });

  it('survives empty and malformed values', () => {
    const g = createSeqGate();
    expect(g.fresh(null)).toEqual([]);
    expect(g.fresh({ items: 'x' as never })).toEqual([]);
    expect(g.fresh({ seq: 1, items: [item(1), { kind: 'x' } as never] }).map((i) => i.seq)).toEqual([1]);
  });
});

describe('sound', () => {
  function fakeAudio() {
    const started: number[] = [];
    class Ctx {
      state = 'running';
      currentTime = 0;
      destination = {};
      createOscillator() {
        const o = { frequency: { value: 0 }, connect: (n: unknown) => n, start: () => started.push(o.frequency.value), stop: () => undefined };
        return o;
      }
      createGain() {
        return { gain: { setValueAtTime: () => undefined, exponentialRampToValueAtTime: () => undefined }, connect: (n: unknown) => n };
      }
      resume() {
        return Promise.resolve();
      }
    }
    return { Ctx: Ctx as unknown as new () => AudioContext, started };
  }

  it('plays each built-in tone as its notes', () => {
    for (const name of Object.keys(TONES)) {
      resetSound();
      const a = fakeAudio();
      expect(playTone(name, a.Ctx)).toBe(true);
      expect(a.started).toEqual(TONES[name]!.map(([f]) => f));
    }
  });

  it('plays nothing for none, an upload or a missing audio engine, and never throws', () => {
    const a = fakeAudio();
    expect(playTone(null, a.Ctx)).toBe(false);
    expect(playTone('upload:abc', a.Ctx)).toBe(false);
    expect(playTone('ding', undefined)).toBe(false);
    class Broken {
      constructor() {
        throw new Error('blocked');
      }
    }
    expect(playTone('ding', Broken as unknown as new () => AudioContext)).toBe(false);
    expect(a.started).toEqual([]);
  });
});

describe('phone', () => {
  it('calls the bridge with a JSON pattern and tolerates methods an old shell lacks', () => {
    const calls: unknown[][] = [];
    const bridge = { vibrate: (p: string) => calls.push(['vibrate', p]), wake: () => calls.push(['wake']), setPcLocked: (b: boolean) => calls.push(['lock', b]) };
    const p = phoneOf(bridge);
    p.vibrate([200, 100, 200]);
    p.wake();
    p.setPcLocked(true);
    p.setNight(true);
    expect(calls).toEqual([['vibrate', '[200,100,200]'], ['wake'], ['lock', true]]);
    const none = phoneOf(null);
    expect(() => {
      none.vibrate([1]);
      none.wake();
      none.setNight(false);
      none.setPcLocked(false);
    }).not.toThrow();
    expect(none.careState()).toBeNull();
    expect(none.lockNight()).toBe(false);
  });

  it('survives a bridge that throws', () => {
    const p = phoneOf({ wake: () => { throw new Error('gone'); } });
    expect(() => p.wake()).not.toThrow();
  });

  it('reads care state and settings from JSON text', () => {
    expect(parseCare('{"mode":"night","black":true,"clock":false}')).toEqual({ mode: 'night', black: true, clock: false });
    expect(parseCare({ mode: 'weird', black: 1 })).toEqual({ mode: 'active', black: false, clock: false });
    expect(parseCare('nope')).toBeNull();
    expect(parseCare(null)).toBeNull();
    expect(phoneOf({ careState: () => '{"mode":"dim","black":false,"clock":true}' }).careState()).toEqual({ mode: 'dim', black: false, clock: true });
    expect(phoneOf({ careSettings: () => '{"lockNight":true}' }).lockNight()).toBe(true);
    expect(phoneOf({ careSettings: () => '{"lockNight":false}', setPcLocked: () => undefined }).lockNight()).toBe(false);
    expect(phoneOf({ setPcLocked: () => undefined }).lockNight()).toBe(true);
  });

  it('reads the lock state as a boolean or an object, and unknown stays unknown', () => {
    expect(lockedOf(true)).toBe(true);
    expect(lockedOf(false)).toBe(false);
    expect(lockedOf({ locked: true })).toBe(true);
    expect(lockedOf({ on: false })).toBe(false);
    expect(lockedOf({ locked: null })).toBeNull();
    expect(lockedOf(null)).toBeNull();
    expect(lockedOf('yes')).toBeNull();
  });
});

function fakePhone(over: Partial<Phone> = {}): Phone & { log: string[] } {
  const log: string[] = [];
  return {
    log,
    vibrate: (p) => log.push(`vibrate:${JSON.stringify(p)}`),
    wake: () => log.push('wake'),
    setNight: (on) => log.push(`night:${on}`),
    setPcLocked: (on) => log.push(`locked:${on}`),
    careState: () => null,
    lockNight: () => true,
    ...over
  };
}

describe('startLive', () => {
  function setup(phone = fakePhone()) {
    const env = makeDeps();
    const toasts: string[] = [];
    const pages: Array<[string, number]> = [];
    const refresh = vi.fn();
    const sounds: Array<string | null> = [];
    const live = startLive(env.session, phone, { toast: (n) => toasts.push(`${n.kind}:${n.title}`), page: (p, s) => pages.push([p, s]), refresh }, 'Notification', (s) => sounds.push(s));
    return { ...env, phone, toasts, pages, refresh, sounds, live };
  }
  const n = (seq: number, data: object = {}) => ({ seq, kind: 'notify', data: { title: `T${seq}`, ...data }, ts: 1 });

  it('subscribes to notify, events and (when care wants it) pc.locked', () => {
    const a = setup();
    const subs = JSON.stringify(a.ws.sent.filter((m) => m.t === 'sub'));
    for (const t of ['notify', 'events', 'pc.locked']) expect(subs).toContain(`"${t}"`);
    const b = setup(fakePhone({ lockNight: () => false }));
    expect(JSON.stringify(b.ws.sent.filter((m) => m.t === 'sub'))).not.toContain('pc.locked');
  });

  it('does not replay the ring on start or on reconnect, and shows new notifications with wake, buzz and tone', () => {
    const a = setup();
    snap(a.ws, 'notify', { seq: 2, items: [n(1), n(2)] });
    expect(a.toasts).toEqual([]);
    snap(a.ws, 'notify', { seq: 3, items: [n(1), n(2), n(3, { level: 'warn', wake: true, vibrate: 'short', sound: 'ding' })] });
    expect(a.toasts).toEqual(['warn:T3']);
    expect(a.phone.log).toEqual(['wake', 'vibrate:[60]']);
    expect(a.sounds).toEqual(['ding']);
    snap(a.ws, 'notify', { seq: 3, items: [n(1), n(2), n(3)] });
    expect(a.toasts).toHaveLength(1);
  });

  it('shows several notifications that arrive in one patch, oldest first', () => {
    const a = setup();
    snap(a.ws, 'notify', { seq: 1, items: [n(1)] });
    snap(a.ws, 'notify', { seq: 4, items: [n(4), n(3), n(2), n(1)] });
    expect(a.toasts).toEqual(['info:T2', 'info:T3', 'info:T4']);
  });

  it('ignores the loading state instead of taking it as the baseline', () => {
    const a = setup();
    a.ws.push({ t: 'gone', topic: 'notify', reason: 'error' });
    flushSync();
    snap(a.ws, 'notify', { seq: 9, items: [n(9)] });
    expect(a.toasts).toEqual([]);
  });

  it('switches pages, refreshes and sets night from events', () => {
    const a = setup();
    snap(a.ws, 'events', { seq: 1, items: [{ seq: 1, kind: 'page', data: { page: 'old' } }] });
    snap(a.ws, 'events', {
      seq: 5,
      items: [
        { seq: 2, kind: 'page', data: { page: 'system', countdown: 5 } },
        { seq: 3, kind: 'page', data: { page: 'back', countdown: 500 } },
        { seq: 4, kind: 'refresh', data: null },
        { seq: 5, kind: 'night', data: { on: true } },
        { seq: 6, kind: 'night', data: { on: 'yes' } },
        { seq: 7, kind: 'notify', data: { title: 'not here' } }
      ]
    });
    expect(a.pages).toEqual([['system', 5], ['back', 60]]);
    expect(a.refresh).toHaveBeenCalledTimes(1);
    expect(a.phone.log).toEqual(['night:true']);
    expect(a.toasts).toEqual([]);
  });

  it('forwards pc.locked to setPcLocked once per change', () => {
    const a = setup();
    snap(a.ws, 'pc.locked', true);
    snap(a.ws, 'pc.locked', true);
    snap(a.ws, 'pc.locked', { locked: false });
    snap(a.ws, 'pc.locked', { locked: null });
    expect(a.phone.log).toEqual(['locked:true', 'locked:false']);
  });

  it('stops watching the lock when care no longer wants it, and stops everything on stop', () => {
    let want = true;
    const a = setup(fakePhone({ lockNight: () => want }));
    want = false;
    a.live.refreshLock();
    expect(a.ws.sent.some((m) => m.t === 'unsub')).toBe(false); // released after the grace period
    snap(a.ws, 'pc.locked', true);
    expect(a.phone.log).toEqual([]);
    a.live.stop();
    snap(a.ws, 'notify', { seq: 1, items: [n(1)] });
    snap(a.ws, 'notify', { seq: 2, items: [n(2)] });
    expect(a.toasts).toEqual([]);
  });
});

describe('toasts', () => {
  const notice = (title: string, seconds = 5) => ({ title, text: '', kind: 'info' as const, seconds, wake: false, page: null, sound: null, vibrate: null });

  it('removes a toast after its seconds and keeps at most three', () => {
    vi.useFakeTimers();
    const t = createToasts();
    let list: string[] = [];
    t.items.subscribe((l) => (list = l.map((x) => x.title)));
    t.push(notice('a', 2));
    t.push(notice('b', 10));
    expect(list).toEqual(['a', 'b']);
    vi.advanceTimersByTime(2100);
    expect(list).toEqual(['b']);
    for (const x of ['c', 'd', 'e']) t.push(notice(x));
    expect(list).toHaveLength(MAX_TOASTS);
    expect(list).toEqual(['c', 'd', 'e']);
    vi.advanceTimersByTime(11_000);
    expect(list).toEqual([]);
  });

  it('dismisses one and clears all, leaving no timer behind', () => {
    vi.useFakeTimers();
    const t = createToasts();
    let list: number[] = [];
    t.items.subscribe((l) => (list = l.map((x) => x.id)));
    const a = t.push(notice('a'));
    t.push(notice('b'));
    t.dismiss(a);
    expect(list).toHaveLength(1);
    t.clear();
    expect(list).toEqual([]);
    expect(vi.getTimerCount()).toBe(0);
  });
});

describe('page card', () => {
  it('counts down and goes, or stays, or goes now', () => {
    vi.useFakeTimers();
    const go = vi.fn();
    const c = createPageCard(go);
    let card: { page: string; secondsLeft: number } | null = null;
    c.card.subscribe((v) => (card = v));
    c.start('system', 3);
    expect(card).toEqual({ page: 'system', secondsLeft: 3 });
    vi.advanceTimersByTime(1000);
    expect(card).toEqual({ page: 'system', secondsLeft: 2 });
    vi.advanceTimersByTime(2000);
    expect(go).toHaveBeenCalledWith('system');
    expect(card).toBeNull();
    c.start('a', 5);
    c.stay();
    vi.advanceTimersByTime(10_000);
    expect(go).toHaveBeenCalledTimes(1);
    c.start('b', 5);
    c.now();
    expect(go).toHaveBeenLastCalledWith('b');
    expect(vi.getTimerCount()).toBe(0);
  });

  it('goes at once without a countdown, and a newer request replaces the card', () => {
    vi.useFakeTimers();
    const go = vi.fn();
    const c = createPageCard(go);
    c.start('x', 0);
    expect(go).toHaveBeenCalledWith('x');
    c.start('a', 5);
    c.start('b', 5);
    vi.advanceTimersByTime(5000);
    expect(go).toHaveBeenCalledTimes(2);
    expect(go).toHaveBeenLastCalledWith('b');
  });
});
