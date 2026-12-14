// Notifications on the panel (BLUEPRINT.md 17.2, docs/topics-m7.md). The agent normalises the body; the panel still checks every
// field, because the topic can come from a webhook and the strings are shown to a person.
import type { EventItem, EventsTopic, NotifyData } from '@rustydeck/sdk';

export type ToastKind = 'info' | 'ok' | 'warn' | 'crit';

export interface Notice {
  title: string;
  text: string;
  kind: ToastKind;
  /** Seconds the toast stays (1 to 120). */
  seconds: number;
  wake: boolean;
  page: string | null;
  sound: string | null;
  /** Alternating on and off durations in ms, or null for none. */
  vibrate: number[] | null;
}

const PRESETS: Record<string, number[]> = {
  short: [60],
  long: [400],
  double: [80, 80, 80],
  sos: [100, 100, 100, 100, 100, 100, 300, 100, 300, 100, 300, 100, 100, 100, 100, 100, 100]
};

/** Mirrors the bridge limits: at most 20 entries, 2000 ms each, 5000 ms in total. Null for "no vibration". */
export function vibratePattern(v: unknown): number[] | null {
  if (typeof v === 'string') return PRESETS[v] ?? null;
  if (!Array.isArray(v)) return null;
  const out: number[] = [];
  let total = 0;
  for (const x of v.slice(0, 20)) {
    if (typeof x !== 'number' || !Number.isFinite(x)) continue;
    const ms = Math.max(0, Math.min(2000, Math.round(x)));
    if (total + ms > 5000) break;
    total += ms;
    out.push(ms);
  }
  return out.some((n) => n > 0) ? out : null;
}

const str = (v: unknown, max: number): string => (typeof v === 'string' ? v.slice(0, max) : '');

export function toNotice(data: unknown, untitled: string): Notice | null {
  if (data === null || typeof data !== 'object' || Array.isArray(data)) return null;
  const d = data as NotifyData;
  const level = d.level === 'error' || d.level === 'crit' ? 'crit' : d.level === 'warn' || d.level === 'ok' ? d.level : 'info';
  const seconds = typeof d.seconds === 'number' && Number.isFinite(d.seconds) ? Math.max(1, Math.min(120, Math.round(d.seconds))) : 5;
  const sound = typeof d.sound === 'string' && d.sound !== '' && d.sound !== 'none' ? d.sound.slice(0, 80) : null;
  return {
    title: str(d.title, 120).trim() || untitled,
    text: str(d.text, 500).trim(),
    kind: level,
    seconds,
    wake: d.wake === true,
    page: typeof d.page === 'string' && d.page !== '' ? d.page.slice(0, 80) : null,
    sound,
    vibrate: vibratePattern(d.vibrate)
  };
}

/**
 * Events carry a `seq`. A client handles only items newer than the highest seq it has seen, so a reconnect or a coalesced patch
 * never replays old toasts. The first value is the baseline: what is already in the ring happened before this panel looked.
 * A highest seq below the baseline means the agent restarted and counts from 1 again, so the gate starts over.
 */
export function createSeqGate(): { fresh(topic: EventsTopic | null | undefined): EventItem[] } {
  let last: number | null = null;
  return {
    fresh(topic) {
      const items = (Array.isArray(topic?.items) ? topic.items : []).filter((i): i is EventItem => typeof i?.seq === 'number');
      const top = items.reduce((m, i) => Math.max(m, i.seq), typeof topic?.seq === 'number' ? topic.seq : 0);
      if (last === null || top < last) {
        last = top;
        return [];
      }
      const out = items.filter((i) => i.seq > (last as number)).sort((a, b) => a.seq - b.seq);
      last = Math.max(last, top);
      return out;
    }
  };
}
