import { describe, expect, it } from 'vitest';
import { AgentUnavailableError, ApiClient, ApiError, UnauthorizedError } from './api';
import { HubClient, type TopicView } from './hub';
import { t } from './i18n';
import { createMockAgent, demoPhone } from './mock';
import { STARTER_IDS, finishFailure, finishOnboarding, installFailure, readOnboarded, starters } from './onboarding';
import { findTemplate } from './templates';
import { USB_TOPIC, checklist, parseUsbDevices } from './usb';

function setup(options: Parameters<typeof createMockAgent>[0] = {}) {
  const mock = createMockAgent({ onboarded: false, linkDelayMs: 0, ...options });
  return { mock, api: new ApiClient(mock.fetch) };
}

const sleep = (ms: number) => new Promise((r) => setTimeout(r, ms));

describe('starters', () => {
  it('are three templates that exist and need no setup', () => {
    expect(STARTER_IDS).toHaveLength(3);
    expect(starters().map((s) => s.id)).toEqual([...STARTER_IDS]);
  });
});

describe('finishOnboarding', () => {
  it('adds the chosen look as the home page and sets the flag', async () => {
    const { api } = setup();
    expect(await readOnboarded(api)).toBe(false);
    await finishOnboarding(api, findTemplate('home') ?? null);
    expect(await readOnboarded(api)).toBe(true);
    const layout = (await api.getConfig<{ home: string; pages: Array<{ id: string; title: string; widgets: unknown[] }> }>('layouts/default')).data;
    expect(layout.pages.map((p) => p.id)).toEqual(['home', 'home-2']);
    expect(layout.home).toBe('home-2');
    expect(layout.pages[1]?.widgets).toHaveLength(findTemplate('home')?.widgets.length ?? -1);
    expect(layout.pages[1]?.title).toBe(t('tpl.home.title'));
  });

  it('with no look only sets the flag and leaves the layout alone', async () => {
    const { api } = setup();
    const before = await api.getConfig('layouts/default');
    await finishOnboarding(api, null);
    expect(await readOnboarded(api)).toBe(true);
    expect(await api.getConfig('layouts/default')).toEqual(before);
  });

  it('keeps the flag unset when the page cannot be written', async () => {
    const { mock } = setup();
    const failing = new ApiClient(async (input, init) =>
      (init?.method ?? 'GET') === 'PUT' && input.includes('layouts') ? new Response('', { status: 500 }) : mock.fetch(input, init)
    );
    await expect(finishOnboarding(failing, findTemplate('clock') ?? null)).rejects.toBeInstanceOf(ApiError);
    expect(await readOnboarded(failing)).toBe(false);
  });

  it('retries once when the settings changed in between', async () => {
    const { mock } = setup();
    let bumped = false;
    const api = new ApiClient(async (input, init) => {
      if (!bumped && (init?.method ?? 'GET') === 'PUT' && input.endsWith('/settings')) {
        bumped = true;
        const get = await mock.fetch('/api/config/settings');
        const cur = (await get.json()) as { revision: string; data: object };
        await mock.fetch('/api/config/settings', {
          method: 'PUT',
          headers: { 'If-Match': `"${cur.revision}"` },
          body: JSON.stringify({ ...cur.data, units: 'imperial' })
        });
      }
      return mock.fetch(input, init);
    });
    await finishOnboarding(api, null);
    const settings = (await api.getConfig<{ onboarded: boolean; units: string }>('settings')).data;
    expect(settings).toMatchObject({ onboarded: true, units: 'imperial' });
  });
});

describe('install over the demo agent and the hub', () => {
  it('reports apk availability and installs for a ready serial', async () => {
    const { mock, api } = setup();
    expect(await api.getOnboardingStatus()).toEqual({ apkAvailable: true });
    await api.installApp('DEMO0001');
    expect(mock.installs).toEqual(['DEMO0001']);
  });

  it('turns the live checklist from app missing to linked after the install', async () => {
    const { mock, api } = setup();
    const hub = new HubClient(mock.openSocket);
    const seen: string[] = [];
    const stop = hub.watch(USB_TOPIC, (v: TopicView) => {
      if (v.data !== undefined) seen.push(checklist(parseUsbDevices(v.data)).next.kind);
    });
    await sleep(10);
    expect(seen.at(-1)).toBe('install');
    await api.installApp('DEMO0001');
    await sleep(20);
    expect(seen.at(-1)).toBe('done');
    stop();
  });

  it('refuses unknown and not-ready phones with typed errors', async () => {
    const { api } = setup({ devices: [{ ...demoPhone(), serial: 'P2', state: 'unauthorized' }] });
    const unknown = await api.installApp('NOPE').catch((e: unknown) => e);
    expect(unknown).toMatchObject({ status: 404, code: 'unknown_device' });
    const notReady = await api.installApp('P2').catch((e: unknown) => e);
    expect(notReady).toMatchObject({ status: 409, code: 'device_not_ready' });
  });

  it('keeps a 503 with a code apart from an agent outage', async () => {
    const { api } = setup({ apkAvailable: false });
    const e = await api.installApp('DEMO0001').catch((x: unknown) => x);
    expect(e).toBeInstanceOf(ApiError);
    expect(e).toMatchObject({ status: 503, code: 'apk_missing' });
  });
});

describe('failure text', () => {
  const err = (status: number, code: string, body: Record<string, unknown> = {}) => new ApiError('x', status, code, { error: code, ...body });

  it('has a plain sentence for every code the agent sends', () => {
    const cases: Array<[unknown, string]> = [
      [err(503, 'apk_missing'), 'install.err.apk_missing'],
      [err(503, 'adb_missing'), 'install.err.adb_missing'],
      [err(409, 'device_not_ready'), 'install.err.device_not_ready'],
      [err(404, 'unknown_device'), 'install.err.unknown_device'],
      [err(409, 'busy'), 'install.err.busy'],
      [err(504, 'install_timeout'), 'install.err.timeout'],
      [err(429, 'rate_limited', { retryAfterSecs: 42 }), 'install.err.rate_limited'],
      [err(502, 'install_failed', { reason: 'INSTALL_FAILED_USER_RESTRICTED' }), 'install.reason.restricted'],
      [err(502, 'install_failed', { reason: 'INSTALL_FAILED_OLDER_SDK' }), 'install.reason.oldSdk'],
      [err(502, 'install_failed', { reason: 'INSTALL_FAILED_SOMETHING_NEW' }), 'install.err.refused'],
      [err(503, 'onboarding_unavailable'), 'install.err.unavailable'],
      [err(502, 'adb_error'), 'install.err.generic'],
      [new AgentUnavailableError('down'), 'api.unavailable'],
      [new UnauthorizedError('no'), 'api.unauthorized'],
      [new Error('boom'), 'install.err.generic']
    ];
    for (const [error, key] of cases) {
      const f = installFailure(error);
      expect(f.key).toBe(key);
      const text = t(f.key, f.params);
      expect(text).not.toMatch(/\{\w+\}/);
      expect(text).not.toContain('\u2014');
    }
    expect(t('install.err.rate_limited', installFailure(err(429, 'rate_limited', { retryAfterSecs: 42 })).params)).toContain('42 s');
  });

  it('describes a failed finish', () => {
    expect(finishFailure(new AgentUnavailableError('x')).key).toBe('api.unavailable');
    expect(finishFailure(new ApiError('x', 500)).params).toEqual({ status: 500 });
  });
});