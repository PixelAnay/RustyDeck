// Protocol session: hello, subscriptions with reference counts, resync, actions, reconnect with backoff.
// Widgets never see this class directly; they get topics and actions through the widget context.
import { LOADING, readable, writable, type ActionResult, type Readable, type TopicState, type Writable } from '@rustydeck/sdk';
import { TopicStore, type ServerMsg } from './topics';
import type { SocketLike, Transport } from '../transport/types';

export type ConnStatus = 'connecting' | 'online' | 'offline';

/** Topics that stay subscribed while the panel is paused (screen off). */
const ALWAYS_ON = new Set(['layout', 'events', 'notify', 'approvals', 'pc.locked', 'appearance', 'settings.public', 'phone.care']);

export interface SessionOptions {
  transport: Transport;
  /** How long a topic stays subscribed after its last widget unmounts. Swiping back and forth then costs nothing. */
  graceMs?: number;
  actTimeoutMs?: number;
  now?: () => number;
  /** Extra fields for the hello message (locale, screen). */
  hello?: Record<string, unknown>;
}

interface Want {
  count: number;
  every?: number;
  /** True once a `sub` was sent on the current connection. */
  sent: boolean;
  timer?: ReturnType<typeof setTimeout>;
}

export class Session {
  readonly store: TopicStore;
  readonly status: Writable<ConnStatus> = writable<ConnStatus>('connecting');
  /** Time (ms) of the last message heard before the connection dropped. Null until a drop happens. */
  readonly lastSeen: Writable<number | null> = writable<number | null>(null);
  readonly agent: Writable<{ agent: string; host: string } | null> = writable<{ agent: string; host: string } | null>(null);
  /** Consecutive connection attempts that closed without ever opening. Reset when a socket opens. */
  readonly openFailures: Writable<number> = writable<number>(0);
  /** True after the agent said ye with reason evoked. The session stops reconnecting until estart(). */
  readonly revoked: Writable<boolean> = writable<boolean>(false);
  /** Events from the agent (`evt`), newest last. Consumers read and clear. */
  onEvent: ((kind: string, data: unknown, seq: number) => void) | null = null;

  private ws: SocketLike | null = null;
  private wants = new Map<string, Want>();
  private readers = new Map<string, Readable<TopicState<unknown>>>();
  private pending = new Map<number, { resolve: (r: ActionResult) => void; timer: ReturnType<typeof setTimeout> }>();
  private req = 0;
  private delay = 500;
  private reconnect: ReturnType<typeof setTimeout> | undefined;
  private watchdog: ReturnType<typeof setTimeout> | undefined;
  private lastMsgAt: number | null = null;
  private stopped = true;
  private halted = false;
  private paused = false;
  private readonly graceMs: number;
  private readonly actTimeoutMs: number;
  private readonly now: () => number;

  constructor(private opts: SessionOptions) {
    this.graceMs = opts.graceMs ?? 10_000;
    this.actTimeoutMs = opts.actTimeoutMs ?? 8_000;
    this.now = opts.now ?? Date.now;
    this.store = new TopicStore((topic) => this.send({ t: 'resync', topic }), this.now);
  }

  get kind(): string {
    return this.opts.transport.kind;
  }

  start(): void {
    if (!this.stopped) return;
    this.stopped = false;
    this.open();
  }

  stop(): void {
    this.stopped = true;
    clearTimeout(this.reconnect);
    clearTimeout(this.watchdog);
    for (const w of this.wants.values()) clearTimeout(w.timer);
    this.failPending('offline', 'Session stopped.');
    this.ws?.close();
  }

  /** Stops reconnecting and closes the socket, but keeps topics and subscribers so estart() can resume. */
  halt(): void {
    this.halted = true;
    clearTimeout(this.reconnect);
    this.ws?.close();
  }

  /** Resumes after halt() or a revoke, for example once the browser has been paired again. */
  restart(): void {
    this.halted = false;
    this.delay = 500;
    this.revoked.set(false);
    this.openFailures.set(0);
    if (this.stopped || this.ws) return;
    clearTimeout(this.reconnect);
    this.status.set('connecting');
    this.open();
  }

  /** Subscribes to a topic (reference counted). Returns a release function. */
  retain(topic: string, every?: number): () => void {
    let w = this.wants.get(topic);
    if (!w) this.wants.set(topic, (w = { count: 0, every, sent: false }));
    clearTimeout(w.timer);
    w.timer = undefined;
    w.count += 1;
    this.sendSub([topic]);
    let released = false;
    return () => {
      if (released) return;
      released = true;
      const cur = this.wants.get(topic);
      if (!cur) return;
      cur.count -= 1;
      if (cur.count > 0 || ALWAYS_ON.has(topic)) return;
      cur.timer = setTimeout(() => this.drop(topic), this.graceMs);
    };
  }

  /** Reactive state of one topic. Subscribing retains the topic, the last unsubscribe releases it. */
  topic<T>(id: string, every?: number): Readable<TopicState<T>> {
    let r = this.readers.get(id);
    if (!r) {
      r = readable<TopicState<unknown>>(LOADING, (set) => {
        const release = this.retain(id, every);
        const update = (): void => set(this.store.state(id));
        const off = this.store.listen(id, update);
        update();
        return () => {
          off();
          release();
        };
      });
      this.readers.set(id, r);
    }
    return r as Readable<TopicState<T>>;
  }

  act(action: string, args?: unknown): Promise<ActionResult> {
    if (!this.ws || this.ws.readyState !== 1) {
      return Promise.resolve({ ok: false, error: { code: 'offline', message: 'Not connected to the PC.' } });
    }
    const req = ++this.req;
    return new Promise<ActionResult>((resolve) => {
      const timer = setTimeout(() => {
        this.pending.delete(req);
        resolve({ ok: false, error: { code: 'timeout', message: 'The PC did not answer.' } });
      }, this.actTimeoutMs);
      this.pending.set(req, { resolve, timer });
      this.send({ t: 'act', req, action, ...(args === undefined ? {} : { args }) });
    });
  }

  /** Screen off or app paused: unsubscribe from everything except layout and events. */
  setPaused(paused: boolean): void {
    if (this.paused === paused) return;
    this.paused = paused;
    if (paused) {
      for (const [topic, w] of this.wants) {
        if (ALWAYS_ON.has(topic)) continue;
        this.unsubscribe(topic, w);
      }
    } else {
      this.sendSub([...this.wants.keys()]);
    }
  }

  /** Asks the agent for a fresh snapshot of every subscribed topic (the efresh event: reload the layout and data). */
  resyncAll(): void {
    for (const [topic, w] of this.wants) if (w.sent) this.send({ t: 'resync', topic });
  }

  /** Topics currently subscribed on the wire, for tests and diagnostics. */
  subscribed(): string[] {
    return [...this.wants].filter(([, w]) => w.sent).map(([t]) => t);
  }

  private drop(topic: string): void {
    const w = this.wants.get(topic);
    if (!w || w.count > 0) return;
    this.unsubscribe(topic, w);
    this.wants.delete(topic);
  }

  private unsubscribe(topic: string, w: Want): void {
    clearTimeout(w.timer);
    w.timer = undefined;
    if (w.sent) this.send({ t: 'unsub', topics: [topic] });
    w.sent = false;
    this.store.forget(topic);
  }

  private sendSub(topics: string[]): void {
    if (!this.ws || this.ws.readyState !== 1) return;
    const fresh = topics.filter((t) => {
      const w = this.wants.get(t);
      return w && w.count > 0 && !w.sent && (!this.paused || ALWAYS_ON.has(t));
    });
    if (fresh.length === 0) return;
    for (const t of fresh) (this.wants.get(t) as Want).sent = true;
    this.send({ t: 'sub', topics: fresh.map((topic) => ({ topic, ...((this.wants.get(topic) as Want).every ? { every: (this.wants.get(topic) as Want).every } : {}) })) });
  }

  private send(msg: object): void {
    if (this.ws && this.ws.readyState === 1) this.ws.send(JSON.stringify(msg));
  }

  private arm(): void {
    clearTimeout(this.watchdog);
    // The agent pings every 15 s. Silence for 40 s means the link is dead.
    this.watchdog = setTimeout(() => this.ws?.close(), 40_000);
  }

  private failPending(code: string, message: string): void {
    for (const p of this.pending.values()) {
      clearTimeout(p.timer);
      p.resolve({ ok: false, error: { code, message } });
    }
    this.pending.clear();
  }

  private open(): void {
    const ws = this.opts.transport.open();
    this.ws = ws;
    let opened = false;
    ws.onopen = () => {
      if (this.ws !== ws) return;
      opened = true;
      this.openFailures.set(0);
      this.delay = 500;
      this.store.resetPending();
      for (const w of this.wants.values()) w.sent = false;
      ws.send(JSON.stringify({ t: 'hello', proto: 1, client: { kind: this.opts.transport.kind, ...this.opts.hello } }));
      this.status.set('online');
      this.arm();
      this.sendSub([...this.wants.keys()]);
    };
    ws.onmessage = (ev) => {
      if (this.ws !== ws) return;
      this.lastMsgAt = this.now();
      this.arm();
      let msg: ServerMsg;
      try {
        msg = JSON.parse(String(ev.data)) as ServerMsg;
      } catch {
        return;
      }
      if (msg === null || typeof msg !== 'object') return;
      if (msg.t === 'welcome') this.agent.set({ agent: String(msg.agent), host: String(msg.host) });
      else if (msg.t === 'res') this.settle(msg);
      else if (msg.t === 'evt') this.onEvent?.(String(msg.kind), msg.data, Number(msg.seq));
      else if (msg.t === 'bye') {
        if (msg.reason === 'revoked') {
          this.halted = true;
          this.revoked.set(true);
        }
      }
      else this.store.handle(msg);
    };
    ws.onclose = () => {
      if (this.ws !== ws) return;
      clearTimeout(this.watchdog);
      this.ws = null;
      for (const w of this.wants.values()) w.sent = false;
      this.failPending('offline', 'Connection lost.');
      if (this.lastMsgAt !== null) this.lastSeen.set(this.lastMsgAt);
      this.status.set('offline');
      if (!opened) this.openFailures.update((n) => n + 1);
      if (this.stopped || this.halted) return;
      this.reconnect = setTimeout(() => this.open(), this.delay);
      this.delay = Math.min(this.delay * 2, 10_000);
    };
    ws.onerror = () => ws.close();
  }

  private settle(msg: Extract<ServerMsg, { t: 'res' }>): void {
    const p = this.pending.get(msg.req);
    if (!p) return;
    clearTimeout(p.timer);
    this.pending.delete(msg.req);
    p.resolve(msg.ok ? (msg.data === undefined ? { ok: true } : { ok: true, data: msg.data }) : { ok: false, error: msg.error ?? { code: 'failed', message: 'The action failed.' } });
  }
}


