// A small typed client for the agent's hub WebSocket (BLUEPRINT.md 9). The editor uses it for live status such as
// `devices.usb`. It speaks hello, sub, snap, patch (RFC 7386), resync and gone, and reconnects with backoff while
// anything is watching. The socket is injected so tests and the demo agent can replace the network.
import { PROTO, type ClientMsg, type ServerMsg } from '@rustydeck/protocol';

/** The part of a WebSocket the client needs. */
export interface SocketLike {
  onopen: (() => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: (() => void) | null;
  onerror: (() => void) | null;
  send(data: string): void;
  close(): void;
}

export type HubStatus = 'connecting' | 'live' | 'reconnecting';

/** What a watcher sees for one topic. `data` is undefined until the first snapshot arrives. */
export interface TopicView {
  status: HubStatus;
  data: unknown;
  /** The agent dropped the topic, with its reason (`not_supported`, `needs_setup`, `error`, `permission`). */
  gone: string | null;
}

export interface Timers {
  set(fn: () => void, ms: number): number;
  clear(id: number): void;
}

const UNSAFE_KEYS = new Set(['__proto__', 'constructor', 'prototype']);

function isRecord(v: unknown): v is Record<string, unknown> {
  return v !== null && typeof v === 'object' && !Array.isArray(v);
}

/** RFC 7386 merge patch. Arrays and scalars replace, `null` deletes. Never mutates its input. */
export function applyMergePatch(target: unknown, patch: unknown): unknown {
  if (!isRecord(patch)) return patch;
  const out: Record<string, unknown> = isRecord(target) ? { ...target } : {};
  for (const [k, v] of Object.entries(patch)) {
    if (UNSAFE_KEYS.has(k)) continue;
    if (v === null) delete out[k];
    else out[k] = applyMergePatch(out[k], v);
  }
  return out;
}

const BACKOFF_MS = [500, 1000, 2000, 4000, 8000] as const;

const browserTimers: Timers = {
  set: (fn, ms) => window.setTimeout(fn, ms),
  clear: (id) => window.clearTimeout(id)
};

interface Entry {
  rev: number;
  data: unknown;
}

export class HubClient {
  private socket: SocketLike | null = null;
  private status: HubStatus = 'connecting';
  private readonly watchers = new Map<string, Set<(view: TopicView) => void>>();
  private readonly entries = new Map<string, Entry>();
  private readonly gone = new Map<string, string>();
  private attempt = 0;
  private retryTimer: number | null = null;

  constructor(
    private readonly open: () => SocketLike,
    private readonly timers: Timers = browserTimers
  ) {}

  /** Calls `listener` now and on every change. Returns the function that stops watching. */
  watch(topic: string, listener: (view: TopicView) => void): () => void {
    let set = this.watchers.get(topic);
    const isNewTopic = !set;
    if (!set) {
      set = new Set();
      this.watchers.set(topic, set);
    }
    set.add(listener);
    listener(this.view(topic));
    if (this.socket === null && this.retryTimer === null) this.connect();
    else if (isNewTopic && this.status === 'live') this.send({ t: 'sub', topics: [{ topic }] });
    return () => {
      const current = this.watchers.get(topic);
      if (!current) return;
      current.delete(listener);
      if (current.size === 0) {
        this.watchers.delete(topic);
        this.entries.delete(topic);
        this.gone.delete(topic);
        if (this.status === 'live') this.send({ t: 'unsub', topics: [topic] });
      }
      if (this.watchers.size === 0) this.shutdown();
    };
  }

  private view(topic: string): TopicView {
    return { status: this.status, data: this.entries.get(topic)?.data, gone: this.gone.get(topic) ?? null };
  }

  private notify(topic?: string): void {
    const topics = topic === undefined ? [...this.watchers.keys()] : [topic];
    for (const name of topics) {
      for (const listener of [...(this.watchers.get(name) ?? [])]) listener(this.view(name));
    }
  }

  private setStatus(next: HubStatus): void {
    if (this.status === next) return;
    this.status = next;
    this.notify();
  }

  private send(msg: ClientMsg): void {
    try {
      this.socket?.send(JSON.stringify(msg));
    } catch {
      // The close handler reconnects; a message lost on a dying socket is replaced by the new snapshot.
    }
  }

  private connect(): void {
    this.retryTimer = null;
    let socket: SocketLike;
    try {
      socket = this.open();
    } catch {
      this.scheduleRetry();
      return;
    }
    this.socket = socket;
    socket.onopen = () => {
      if (this.socket !== socket) return;
      this.attempt = 0;
      this.send({ t: 'hello', proto: PROTO, client: { kind: 'editor' } });
      this.send({ t: 'sub', topics: [...this.watchers.keys()].map((topic) => ({ topic })) });
      this.setStatus('live');
    };
    socket.onmessage = (ev) => {
      if (this.socket === socket) this.handle(ev.data);
    };
    const lost = (): void => {
      if (this.socket !== socket) return;
      this.socket = null;
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      try {
        socket.close();
      } catch {
        // Already closed.
      }
      if (this.watchers.size > 0) this.scheduleRetry();
    };
    socket.onclose = lost;
    socket.onerror = lost;
  }

  private scheduleRetry(): void {
    this.setStatus('reconnecting');
    const wait = BACKOFF_MS[Math.min(this.attempt, BACKOFF_MS.length - 1)] ?? 8000;
    this.attempt += 1;
    this.retryTimer = this.timers.set(() => {
      if (this.watchers.size > 0) this.connect();
      else this.retryTimer = null;
    }, wait);
    // The old values stay visible while reconnecting. A fresh snapshot replaces them.
  }

  private shutdown(): void {
    if (this.retryTimer !== null) this.timers.clear(this.retryTimer);
    this.retryTimer = null;
    const socket = this.socket;
    this.socket = null;
    this.attempt = 0;
    this.status = 'connecting';
    if (socket) {
      socket.onopen = socket.onmessage = socket.onclose = socket.onerror = null;
      try {
        socket.close();
      } catch {
        // Already closed.
      }
    }
  }

  private handle(raw: unknown): void {
    if (typeof raw !== 'string') return;
    let msg: ServerMsg;
    try {
      msg = JSON.parse(raw) as ServerMsg;
    } catch {
      return;
    }
    if (!isRecord(msg) || typeof msg.t !== 'string') return;
    switch (msg.t) {
      case 'snap': {
        if (!this.watchers.has(msg.topic)) return;
        this.entries.set(msg.topic, { rev: msg.rev, data: msg.data });
        this.gone.delete(msg.topic);
        this.notify(msg.topic);
        return;
      }
      case 'patch': {
        const cur = this.entries.get(msg.topic);
        if (!this.watchers.has(msg.topic)) return;
        if (!cur || msg.base !== cur.rev) {
          this.send({ t: 'resync', topic: msg.topic });
          return;
        }
        if (msg.rev <= cur.rev) return;
        this.entries.set(msg.topic, { rev: msg.rev, data: applyMergePatch(cur.data, msg.data) });
        this.notify(msg.topic);
        return;
      }
      case 'gone': {
        if (!this.watchers.has(msg.topic)) return;
        this.entries.delete(msg.topic);
        this.gone.set(msg.topic, msg.reason);
        this.notify(msg.topic);
        return;
      }
      case 'bye': {
        // The agent ends the session (shutdown or update). The close handler reconnects.
        this.socket?.close();
        return;
      }
      default:
    }
  }
}

/** A WebSocket to the agent that served this page (or the dev proxy). */
export function openAgentSocket(loc: Pick<Location, 'protocol' | 'host'> = window.location): SocketLike {
  const scheme = loc.protocol === 'https:' ? 'wss' : 'ws';
  return new WebSocket(`${scheme}://${loc.host}/ws`) as unknown as SocketLike;
}
