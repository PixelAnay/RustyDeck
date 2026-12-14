import { androidTransport } from './android';
import { browserTransport } from './browser';
import { previewTransport } from './preview';
import type { Transport } from './types';

/**
 * Picks how the panel reaches data:
 * - inside the Android shell: the native relay
 * - `?demo`: the scripted demo agent (loaded on demand, so it is not part of the normal bundle)
 * - `?preview`: the editor's iframe, layout overrides over the live socket
 * - otherwise: a direct WebSocket to the agent
 */
export async function pickTransport(win: Window = window): Promise<{ transport: Transport; demo: boolean }> {
  const params = new URLSearchParams(win.location.search);
  if (win.RustyDeckNative) return { transport: androidTransport(win.RustyDeckNative), demo: false };
  if (params.has('demo')) {
    const { demoTransport } = await import('./demo');
    return { transport: demoTransport(), demo: true };
  }
  const browser = browserTransport(win.location);
  return { transport: params.has('preview') ? previewTransport(browser, win) : browser, demo: false };
}