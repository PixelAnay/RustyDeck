// Preview adapter (stub). The editor embeds the panel in an iframe and posts layout overrides, so edits show up
// before they are saved. Live data still comes from the real agent socket. Same-origin messages only.
import type { SocketLike, Transport } from './types';

export const PREVIEW_MESSAGE = 'rustydeck.preview.layout';
const OVERRIDE_REV = 1_000_000_000;
// Module level: a reconnect must not restart the counter, or the store would drop the new layout as stale.
let overrides = 0;

export function previewTransport(inner: Transport, win: Window = window): Transport {
  return {
    kind: 'preview',
    open(): SocketLike {
      const ws = inner.open();
      // The real layout would overwrite the override, so layout traffic from the agent is dropped while previewing.
      const wrap: SocketLike = {
        get readyState() {
          return ws.readyState;
        },
        onopen: null,
        onmessage: null,
        onclose: null,
        onerror: null,
        send: (s) => ws.send(s),
        close: () => ws.close()
      };
      const emit = (data: unknown): void => wrap.onmessage?.({ data: JSON.stringify({ t: 'snap', topic: 'layout', rev: OVERRIDE_REV + overrides++, data }) });

      const onMessage = (ev: MessageEvent): void => {
        if (ev.origin !== win.location.origin) return;
        const d = ev.data as { type?: string; layout?: unknown } | null;
        if (d && d.type === PREVIEW_MESSAGE && d.layout && typeof d.layout === 'object') emit(d.layout);
      };
      win.addEventListener('message', onMessage);

      ws.onopen = () => wrap.onopen?.();
      ws.onerror = () => wrap.onerror?.();
      ws.onclose = () => {
        win.removeEventListener('message', onMessage);
        wrap.onclose?.();
      };
      ws.onmessage = (ev) => {
        try {
          const m = JSON.parse(String(ev.data)) as { topic?: string };
          if (m.topic === 'layout') return;
        } catch {
          return;
        }
        wrap.onmessage?.(ev);
      };
      // Tell the editor the panel is ready for an override.
      win.parent?.postMessage({ type: 'rustydeck.preview.ready' }, win.location.origin);
      return wrap;
    }
  };
}

