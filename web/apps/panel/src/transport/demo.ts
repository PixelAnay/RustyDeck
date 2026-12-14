// Demo transport: a scripted agent for the static demo, the editor's "Demo data" mode and tests.
// Values are invented on purpose and the panel labels them "Demo data" (AGENTS.md, R-17).
import { applyPatch } from '../store/topics';
import type { SocketLike, Transport } from './types';

type Json = Record<string, unknown>;

export function demoLayout(): Json {
  return {
    version: 1,
    grid: { cols: 12, rows: 6 },
    idleReturnSec: 45,
    pages: [
      {
        id: 'home',
        title: 'Home',
        home: true,
        widgets: [
          { id: 'clock', type: 'clock', at: [0, 0, 4, 2] },
          { id: 'cpu', type: 'metric', at: [4, 0, 4, 3], options: { metric: 'sys.cpu.usage', style: 'gauge', warnAt: 70, critAt: 90 } },
          { id: 'mem', type: 'metric', at: [8, 0, 4, 2], options: { metric: 'sys.mem.usage', style: 'tile', warnAt: 80 } },
          { id: 'player', type: 'now-playing', at: [0, 2, 4, 3] },
          { id: 'net', type: 'metric', at: [4, 3, 4, 3], options: { metric: 'sys.net.rxBps', style: 'chart', label: 'Download' } },
          { id: 'vol', type: 'volume', at: [8, 2, 4, 2] },
          { id: 'acts', type: 'action-grid', at: [8, 4, 4, 2], options: { label: 'Media', actions: [{ id: 'media.prev', label: 'Previous' }, { id: 'media.playPause', label: 'Play or pause' }, { id: 'media.next', label: 'Next' }] } },
          { id: 'title', type: 'title', at: [0, 5, 4, 1], options: { text: 'Desk' } }
        ]
      },
      {
        id: 'info',
        title: 'Info',
        widgets: [
          { id: 'meters', type: 'meters', at: [0, 0, 4, 3], options: { label: 'Computer' } },
          { id: 'weather', type: 'weather', at: [4, 0, 4, 3] },
          { id: 'inbox', type: 'inbox', at: [8, 0, 4, 4] },
          { id: 'value', type: 'value', at: [0, 3, 4, 2], options: { key: 'build', label: 'Build time', unit: 's' } },
          { id: 'note', type: 'note', at: [4, 3, 4, 2], options: { label: 'Note', text: 'Demo data. Nothing on this page comes from a real computer.' } }
        ]
      }
    ]
  };
}

/** Merge patch from `a` to `b`, enough for flat and one-level nested objects. */
export function makePatch(a: unknown, b: unknown): unknown {
  if (a === null || typeof a !== 'object' || Array.isArray(a) || b === null || typeof b !== 'object' || Array.isArray(b)) return b;
  const out: Json = {};
  const x = a as Json;
  const y = b as Json;
  for (const k of Object.keys(y)) {
    if (JSON.stringify(x[k]) === JSON.stringify(y[k])) continue;
    out[k] = makePatch(x[k], y[k]);
  }
  for (const k of Object.keys(x)) if (!(k in y)) out[k] = null;
  return out;
}

const HISTORY = 40;

export class DemoAgent {
  private tick = 0;
  private readonly t0 = Date.now();
  private playing = true;
  private volume = 42;
  private muted = false;
  private cpuH: number[] = [];
  private rxH: number[] = [];
  private readonly last = new Map<string, { rev: number; data: unknown }>();
  private readonly subs = new Set<string>();

  constructor(private emit: (msg: object) => void) {
    for (let i = 0; i < HISTORY; i++) this.step();
  }

  private step(): void {
    this.tick += 1;
    const t = this.tick;
    this.cpuH = [...this.cpuH, Math.round((38 + 30 * Math.sin(t / 5)) * 10) / 10].slice(-HISTORY);
    this.rxH = [...this.rxH, Math.round(1.2e6 * (1.5 + Math.sin(t / 3)))].slice(-HISTORY);
  }

  value(topic: string): unknown {
    const t = this.tick;
    switch (topic) {
      case 'layout':
        return demoLayout();
      case 'sys.cpu':
        return { usage: this.cpuH[this.cpuH.length - 1], history: this.cpuH };
      case 'sys.mem':
        return { usage: Math.round((55 + 10 * Math.cos(t / 11)) * 10) / 10, usedBytes: 8.8e9, totalBytes: 16e9 };
      case 'sys.net':
        return { rxBps: this.rxH[this.rxH.length - 1], txBps: 2e5, rxHistory: this.rxH };
      case 'media.now':
        return { title: 'Sample track', artist: 'Sample artist', playing: this.playing, positionMs: (t * 1000) % 200_000, durationMs: 200_000 };
      case 'audio.master':
        return { volume: this.volume, muted: this.muted };
      case 'weather.now':
        return { tempC: 18.4, condition: 'partly', place: 'Sample city', highC: 21, lowC: 12 };
      case 'inbox':
        return { items: [
          { id: 'a', title: 'Build finished', text: 'Sample project', level: 'ok', at: this.t0 - 4 * 60_000 },
          { id: 'b', title: 'Disk almost full', text: 'Sample drive', level: 'warn', at: this.t0 - 25 * 60_000 },
          { id: 'c', title: 'Update available', level: 'info', at: this.t0 - 2 * 3_600_000 }
        ] };
      case 'push.build':
        return { value: 41.5 + (t % 5) };
      default:
        return undefined;
    }
  }

  subscribe(topic: string): void {
    this.subs.add(topic);
    const v = this.value(topic);
    if (v === undefined) {
      this.emit({ t: 'gone', topic, reason: 'not_supported' });
      return;
    }
    const rev = (this.last.get(topic)?.rev ?? 0) + 1;
    this.last.set(topic, { rev, data: v });
    this.emit({ t: 'snap', topic, rev, data: v });
  }

  unsubscribe(topic: string): void {
    this.subs.delete(topic);
    this.last.delete(topic);
  }

  get active(): boolean {
    return this.subs.size > 0;
  }

  /** One second of simulated time: send a patch for every subscribed topic whose value changed. */
  advance(): void {
    this.step();
    for (const topic of this.subs) this.publish(topic);
  }

  private publish(topic: string): void {
    const prev = this.last.get(topic);
    const next = this.value(topic);
    if (!prev || next === undefined) return;
    const patch = makePatch(prev.data, next);
    if (patch !== null && typeof patch === 'object' && Object.keys(patch).length === 0) return;
    const rev = prev.rev + 1;
    this.last.set(topic, { rev, data: applyPatch(prev.data, patch) });
    this.emit({ t: 'patch', topic, base: prev.rev, rev, data: patch });
  }

  act(action: string, args: unknown): { ok: boolean; error?: { code: string; message: string } } {
    const a = (args ?? {}) as Json;
    if (action === 'media.playPause') this.playing = !this.playing;
    else if (action === 'audio.master.set' && typeof a.value === 'number') this.volume = Math.min(100, Math.max(0, Math.round(a.value)));
    else if (action === 'audio.master.mute') this.muted = typeof a.value === 'boolean' ? a.value : !this.muted;
    else if (action !== 'media.next' && action !== 'media.prev') return { ok: false, error: { code: 'not_available', message: 'The demo does not run this action.' } };
    for (const topic of ['media.now', 'audio.master']) if (this.subs.has(topic)) this.publish(topic);
    return { ok: true };
  }

  resync(topic: string): void {
    if (this.subs.has(topic)) {
      this.last.delete(topic);
      this.subscribe(topic);
    }
  }
}

class DemoSocket implements SocketLike {
  readyState = 0;
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  private timer: ReturnType<typeof setInterval> | undefined;
  private readonly agent: DemoAgent;

  constructor(private tickMs: number) {
    this.agent = new DemoAgent((m) => this.onmessage?.({ data: JSON.stringify(m) }));
    setTimeout(() => {
      this.readyState = 1;
      this.onopen?.();
    }, 0);
  }

  send(raw: string): void {
    const m = JSON.parse(raw) as { t: string; topics?: Array<{ topic: string } | string>; topic?: string; req?: number; action?: string; args?: unknown };
    if (m.t === 'hello') {
      this.onmessage?.({ data: JSON.stringify({ t: 'welcome', proto: 1, agent: 'demo', host: 'Demo' }) });
    } else if (m.t === 'sub') {
      for (const x of m.topics ?? []) this.agent.subscribe(typeof x === 'string' ? x : x.topic);
      this.ensureTimer();
    } else if (m.t === 'unsub') {
      for (const x of m.topics ?? []) this.agent.unsubscribe(typeof x === 'string' ? x : x.topic);
      if (!this.agent.active) this.stopTimer();
    } else if (m.t === 'resync' && m.topic) {
      this.agent.resync(m.topic);
    } else if (m.t === 'act' && typeof m.req === 'number') {
      const r = this.agent.act(String(m.action), m.args);
      this.onmessage?.({ data: JSON.stringify({ t: 'res', req: m.req, ...r }) });
    }
  }

  private ensureTimer(): void {
    if (this.timer === undefined) this.timer = setInterval(() => this.agent.advance(), this.tickMs);
  }

  private stopTimer(): void {
    clearInterval(this.timer);
    this.timer = undefined;
  }

  close(): void {
    this.stopTimer();
    this.readyState = 3;
    this.onclose?.();
  }
}

export function demoTransport(tickMs = 1000): Transport {
  return { kind: 'demo', open: () => new DemoSocket(tickMs) };
}