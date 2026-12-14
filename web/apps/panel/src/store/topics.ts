// Applies snap/patch/gone messages with revision checks. Pure logic, no DOM.
import { deriveTopicState, type TopicState } from '@rustydeck/sdk';

export type Json = unknown;

export type ServerMsg =
  | { t: 'welcome'; agent: string; host: string }
  | { t: 'snap'; topic: string; rev: number; data: Json }
  | { t: 'patch'; topic: string; base: number; rev: number; data: Json }
  | { t: 'gone'; topic: string; reason: string }
  | { t: 'res'; req: number; ok: boolean; data?: Json; error?: { code: string; message: string } }
  | { t: 'evt'; seq: number; kind: string; data?: Json }
  | { t: 'bye'; reason: string };

const UNSAFE_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

/** RFC 7386 merge patch. Arrays and scalars replace, `null` deletes. Returns a new value and never mutates the input. */
export function applyPatch(target: Json, patch: Json): Json {
  if (patch === null || typeof patch !== 'object' || Array.isArray(patch)) return patch;
  const base: Record<string, Json> =
    target !== null && typeof target === 'object' && !Array.isArray(target) ? { ...(target as Record<string, Json>) } : {};
  for (const [k, v] of Object.entries(patch as Record<string, Json>)) {
    if (UNSAFE_KEYS.has(k)) continue;
    if (v === null) delete base[k];
    else base[k] = applyPatch(base[k], v);
  }
  return base;
}

export interface TopicEntry {
  rev: number;
  data: Json;
}

function isRev(n: unknown): n is number {
  return typeof n === 'number' && Number.isInteger(n) && n >= 0;
}

export class TopicStore {
  readonly topics = new Map<string, TopicEntry>();
  /** Client time (ms) of the last snap or patch per topic. */
  readonly times = new Map<string, number>();
  /** Topics the agent dropped, with its reason. */
  readonly gone = new Map<string, string>();
  /** Topics for which a resync was requested and no snap has arrived yet. Patches for them are dropped. */
  private readonly pending = new Set<string>();
  private readonly listeners = new Map<string, Set<() => void>>();

  /** `resync` is called at most once per topic until the next snap arrives. */
  constructor(
    private resync: (topic: string) => void,
    private now: () => number = Date.now
  ) {}

  /** Returns the topic that changed, or null when the message changed nothing. */
  handle(msg: ServerMsg): string | null {
    switch (msg.t) {
      case 'snap': {
        if (typeof msg.topic !== 'string' || !isRev(msg.rev)) return null;
        // A snap is authoritative, even with a lower revision: the agent may have restarted.
        this.topics.set(msg.topic, { rev: msg.rev, data: msg.data });
        this.accept(msg.topic);
        return msg.topic;
      }
      case 'patch': {
        if (typeof msg.topic !== 'string' || !isRev(msg.rev) || !isRev(msg.base)) return null;
        if (this.pending.has(msg.topic)) return null;
        const cur = this.topics.get(msg.topic);
        if (!cur) return this.askResync(msg.topic);
        if (msg.rev <= cur.rev) return null; // duplicate or old, already applied
        if (msg.base !== cur.rev) return this.askResync(msg.topic);
        this.topics.set(msg.topic, { rev: msg.rev, data: applyPatch(cur.data, msg.data) });
        this.accept(msg.topic);
        return msg.topic;
      }
      case 'gone': {
        if (typeof msg.topic !== 'string') return null;
        this.gone.set(msg.topic, String(msg.reason));
        this.pending.delete(msg.topic);
        this.notify(msg.topic);
        return msg.topic;
      }
      default:
        return null;
    }
  }

  /** Current state of a topic for widgets. */
  state<T>(topic: string): TopicState<T> {
    return deriveTopicState<T>({ data: this.topics.get(topic)?.data, at: this.times.get(topic) ?? null, gone: this.gone.get(topic) ?? null });
  }

  /** Drops everything known about a topic (after unsubscribe), so a later mount shows "loading", not an old value. */
  forget(topic: string): void {
    const had = this.topics.delete(topic) || this.gone.delete(topic);
    this.times.delete(topic);
    this.pending.delete(topic);
    if (had) this.notify(topic);
  }

  /** A new connection starts from scratch: pending resyncs are void because the agent sends fresh snaps on subscribe. */
  resetPending(): void {
    this.pending.clear();
  }

  listen(topic: string, fn: () => void): () => void {
    let set = this.listeners.get(topic);
    if (!set) this.listeners.set(topic, (set = new Set()));
    set.add(fn);
    return () => {
      set.delete(fn);
      if (set.size === 0) this.listeners.delete(topic);
    };
  }

  private accept(topic: string): void {
    this.gone.delete(topic);
    this.pending.delete(topic);
    this.times.set(topic, this.now());
    this.notify(topic);
  }

  private askResync(topic: string): null {
    this.pending.add(topic);
    this.resync(topic);
    return null;
  }

  private notify(topic: string): void {
    for (const fn of [...(this.listeners.get(topic) ?? [])]) fn();
  }
}
