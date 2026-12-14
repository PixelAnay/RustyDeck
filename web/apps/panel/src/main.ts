import './polyfill';
import { mount } from 'svelte';
import { applyTheme, resolveTheme } from '@rustydeck/ui';
import { createFormatters, type PhoneBridge } from '@rustydeck/sdk';
import '@rustydeck/ui/fonts.css';
import '@rustydeck/ui/tokens.css';
import '@rustydeck/ui/base.css';
import './app.css';
import './widgets.css';
import App from './App.svelte';
import { createPanelI18n } from './i18n';
import { Session } from './store/session';
import { pickTransport } from './transport';
import type { PanelDeps } from './widgets/context';
import { createAccess } from './pairing/access';
import { agentReachable } from './pairing/claim';
import { createWakeLock } from './wakelock';

function bootProblem(): string | null {
  const missing: string[] = [];
  if (typeof ResizeObserver === 'undefined') missing.push('ResizeObserver');
  if (typeof Intl === 'undefined' || typeof Intl.PluralRules === 'undefined') missing.push('Intl.PluralRules');
  if (typeof Intl === 'undefined' || typeof Intl.DateTimeFormat === 'undefined') missing.push('Intl.DateTimeFormat');
  return missing.length > 0 ? missing.join(', ') : null;
}

async function boot(): Promise<void> {
  const root = document.getElementById('app') as HTMLElement;
  const params = new URLSearchParams(location.search);
  applyTheme(resolveTheme(params.get('theme') ?? safeGet('rd.theme'), matchMedia('(prefers-color-scheme: dark)').matches));

  const locale = navigator.language || 'en';
  const i18n = createPanelI18n(locale);
  const missing = bootProblem();
  if (missing) {
    // No framework yet: plain text, set with textContent.
    const p = document.createElement('p');
    p.className = 'boot-error';
    p.textContent = `${i18n.t('shell.bootFailed')} (${missing})`;
    root.appendChild(p);
    return;
  }

  const { transport, demo } = await pickTransport();
  const session = new Session({ transport, hello: { locale, screen: { w: screen.width, h: screen.height, dpr: window.devicePixelRatio } } });
  const fmt = createFormatters(locale, i18n.t);
  const deps: PanelDeps = {
    session,
    i18n,
    fmt,
    // The Android shell exposes the whole bridge (bridge.ts) on this object. Browsers have none.
    bridge: (window.RustyDeckNative as unknown as PhoneBridge | undefined) ?? null,
    openSetup: () => {},
    attention: () => {}
  };
  // Pairing and the wake lock only apply to a real browser talking to its own agent. The Android shell keeps its own
  // pairing and screen-on handling, and ?agent= points at another origin the cookie could not be used on.
  const browserPanel = transport.kind === 'browser' && !window.RustyDeckNative && !params.has('agent');
  const access = createAccess({
    session,
    kind: transport.kind,
    browserPairing: browserPanel,
    probe: () => agentReachable(),
    native: window.RustyDeckNative ?? null
  });
  if (browserPanel && !params.has('preview')) createWakeLock().start();
  mount(App, { target: root, props: { session, deps, demo, preview: transport.kind === 'preview', access, native: window.RustyDeckNative ?? null } });
  session.start();
}

function safeGet(key: string): string | null {
  try {
    return localStorage.getItem(key);
  } catch {
    return null;
  }
}

void boot();
