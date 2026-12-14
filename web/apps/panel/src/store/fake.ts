import type { SocketLike, Transport } from '../transport/types';

/** A scripted socket for tests. `sent` holds every JSON message the session wrote. */
export class FakeSocket implements SocketLike {
  readyState = 0;
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  sent: Array<Record<string, unknown>> = [];

  send(data: string): void {
    this.sent.push(JSON.parse(data) as Record<string, unknown>);
  }
  close(): void {
    this.readyState = 3;
    this.onclose?.();
  }
  /** Test helpers. */
  open(): void {
    this.readyState = 1;
    this.onopen?.();
  }
  push(msg: object): void {
    this.onmessage?.({ data: JSON.stringify(msg) });
  }
  types(): string[] {
    return this.sent.map((m) => String(m.t));
  }
  last(t: string): Record<string, unknown> | undefined {
    return [...this.sent].reverse().find((m) => m.t === t);
  }
}

export function fakeTransport(): { transport: Transport; sockets: FakeSocket[] } {
  const sockets: FakeSocket[] = [];
  return {
    sockets,
    transport: {
      kind: 'browser',
      open: () => {
        const s = new FakeSocket();
        sockets.push(s);
        return s;
      }
    }
  };
}
