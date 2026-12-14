// A transport only has to look like a WebSocket. The Session speaks the protocol on top of it.
export interface SocketLike {
  readyState: number;
  onopen: (() => void) | null;
  onmessage: ((ev: { data: unknown }) => void) | null;
  onclose: (() => void) | null;
  onerror: (() => void) | null;
  send(data: string): void;
  close(): void;
}

export type ClientKind = 'browser' | 'android' | 'demo' | 'preview';

export interface Transport {
  kind: ClientKind;
  /** Opens a new socket. Called again after every close, with backoff. */
  open(): SocketLike;
}
