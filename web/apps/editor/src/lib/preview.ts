// postMessage protocol with the panel running in the preview iframe. The names and the same-origin rule match
// web/apps/panel/src/transport/preview.ts exactly: the editor posts `{ type: 'rustydeck.preview.layout', layout }`
// and the panel answers `{ type: 'rustydeck.preview.ready' }` once its socket wrapper exists.
export const PREVIEW_MESSAGE = 'rustydeck.preview.layout';
export const PREVIEW_READY = 'rustydeck.preview.ready';

/** The panel is served by the same agent listener under /panel/ (crates/rustydeck-agent/src/server.rs). */
export const PREVIEW_URL = '/panel/?preview';

export function layoutMessage(layout: Record<string, unknown>): { type: string; layout: Record<string, unknown> } {
  return { type: PREVIEW_MESSAGE, layout };
}

/** True for the panel's "ready" message from the preview frame itself and from our own origin only. */
export function isReadyMessage(ev: { origin: string; source: unknown; data: unknown }, frame: unknown, origin: string): boolean {
  if (ev.origin !== origin || ev.source !== frame) return false;
  const d = ev.data as { type?: unknown } | null;
  return typeof d === 'object' && d !== null && d.type === PREVIEW_READY;
}

export type PreviewStatus = 'off' | 'waiting' | 'ready' | 'unavailable';
