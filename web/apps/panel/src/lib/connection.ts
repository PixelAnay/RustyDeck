// WebSocket connection with backoff. The Android shell will replace this transport later.
import { NativeSocket } from './native';
import { TopicStore, type ServerMsg } from './store';

export type Status = 'connecting' | 'online' | 'offline';

export class Connection {
  status: Status = 'connecting';
  private ws: WebSocket | NativeSocket | null = null;
  private delay = 500;
  private timer = 0;
  private watchdog = 0;
  readonly store: TopicStore;
  private wanted = new Set<string>();

  constructor(private onChange: () => void) {
    this.store = new TopicStore((topic) => this.send({ t: 'resync', topic }));
  }

  get lastError(): string {
    return this.status === 'offline' ? 'Cannot reach the agent. Retrying.' : '';
  }

  subscribe(topics: string[]): void {
    const fresh = topics.filter((t) => !this.wanted.has(t));
    fresh.forEach((t) => this.wanted.add(t));
    if (fresh.length > 0) this.send({ t: 'sub', topics: fresh.map((topic) => ({ topic })) });
  }

  start(): void {
    this.open();
  }

  act(action: string): void {
    this.send({ t: 'act', req: Date.now(), action });
  }

  private send(msg: object): void {
    if (this.ws && this.ws.readyState === 1) this.ws.send(JSON.stringify(msg));
  }

  private setStatus(s: Status): void {
    if (this.status !== s) {
      this.status = s;
      this.onChange();
    }
  }

  private arm(): void {
    clearTimeout(this.watchdog);
    // The agent pings every 15 s; browsers answer pings themselves, so silence for 40 s means dead.
    this.watchdog = window.setTimeout(() => this.ws?.close(), 40000);
  }

  private open(): void {
    const proto = location.protocol === 'https:' ? 'wss' : 'ws';
    const params = new URLSearchParams(location.search);
    const url = params.get('agent') ?? `${proto}://${location.host}/ws`;
    const native = window.RustyDeckNative;
    const ws = native ? new NativeSocket(native) : new WebSocket(url);
    this.ws = ws;
    ws.onopen = () => {
      this.delay = 500;
      ws.send(JSON.stringify({ t: 'hello', proto: 1, client: { kind: 'browser' } }));
      const all = [...this.wanted];
      if (all.length > 0) this.send({ t: 'sub', topics: all.map((topic) => ({ topic })) });
      this.setStatus('online');
      this.arm();
    };
    ws.onmessage = (ev: { data: unknown }) => {
      this.arm();
      let msg: ServerMsg;
      try {
        msg = JSON.parse(String(ev.data)) as ServerMsg;
      } catch {
        return;
      }
      if (this.store.handle(msg) !== null) this.onChange();
    };
    ws.onclose = () => {
      clearTimeout(this.watchdog);
      this.setStatus('offline');
      this.timer = window.setTimeout(() => this.open(), this.delay);
      this.delay = Math.min(this.delay * 2, 10000);
    };
    ws.onerror = () => ws.close();
  }

  stop(): void {
    clearTimeout(this.timer);
    clearTimeout(this.watchdog);
    this.ws?.close();
  }
}



