// WebSocket look-alike backed by the Android shell. The WebView never opens the network
// connection itself; native code owns it (AGENTS.md, Android rules).
import type { SocketLike, Transport } from './types';

export interface NativeBridge {
  connect(): void;
  send(json: string): void;
  close(): void;
  /** Pairing bridge methods (bridge.ts). Optional here because tests and old shells may not have them. */
  pcs?(): string;
  forgetPc?(id: string): boolean;
  selectPc?(id: string): boolean | void;
  pairFromLink?(link: string): boolean;
  startQrScan?(): boolean;
  addPcHost?(id: string, host: string): boolean;
}

declare global {
  interface Window {
    RustyDeckNative?: NativeBridge;
    __rdOpen?: () => void;
    __rdMessage?: (json: string) => void;
    __rdClose?: () => void;
  }
}

export class NativeSocket implements SocketLike {
  readyState = 0;
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: unknown }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;

  constructor(private bridge: NativeBridge, win: Window = window) {
    win.__rdOpen = () => {
      this.readyState = 1;
      this.onopen?.();
    };
    win.__rdMessage = (json) => this.onmessage?.({ data: json });
    win.__rdClose = () => {
      this.readyState = 3;
      this.onclose?.();
    };
    bridge.connect();
  }

  send(json: string): void {
    this.bridge.send(json);
  }

  close(): void {
    this.bridge.close();
  }
}

export function androidTransport(bridge: NativeBridge): Transport {
  return { kind: 'android', open: () => new NativeSocket(bridge) };
}
