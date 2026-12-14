// WebSocket look-alike backed by the Android shell. The WebView never opens the network
// connection itself; native code owns it (AGENTS.md, Android rules).
interface NativeBridge {
  connect(): void;
  send(json: string): void;
  close(): void;
}

declare global {
  interface Window {
    RustyDeckNative?: NativeBridge;
    __rdOpen?: () => void;
    __rdMessage?: (json: string) => void;
    __rdClose?: () => void;
  }
}

export class NativeSocket {
  readyState = 0;
  onopen: (() => void) | null = null;
  onmessage: ((ev: { data: string }) => void) | null = null;
  onclose: (() => void) | null = null;
  onerror: (() => void) | null = null;
  private bridge: NativeBridge;

  constructor(bridge: NativeBridge) {
    this.bridge = bridge;
    window.__rdOpen = () => {
      this.readyState = 1;
      this.onopen?.();
    };
    window.__rdMessage = (json) => this.onmessage?.({ data: json });
    window.__rdClose = () => {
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
