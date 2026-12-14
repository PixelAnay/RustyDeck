import { describe, expect, it } from 'vitest';
import { ApiClient, ApiError, RevisionConflictError } from './api';
import {
  createWebhookKey,
  deleteFont,
  disablePlugin,
  enablePlugin,
  installPlugin,
  installPluginZip,
  loadActions,
  loadAppearance,
  loadFonts,
  loadPlugins,
  loadRules,
  loadThemes,
  loadWebhooks,
  pauseRules,
  removePlugin,
  saveActions,
  saveRules,
  setWebhook,
  testRule,
  testShortcut,
  uploadFont
} from './automation-api';
import { HubClient } from './hub';
import { createMockAgent } from './mock';
import { parseRulesState } from './rules';
import { newShortcut } from './shortcuts';
import { newRule } from './rules';

function setup(now = 1_000_000) {
  const mock = createMockAgent({ now: () => now });
  return { mock, api: new ApiClient(mock.fetch), hub: new HubClient(mock.openSocket) };
}

const keysShortcut = (label: string) => ({ ...newShortcut('keys', []), id: 'sc_mute', label, value: 'F13' });

describe('shortcuts', () => {
  it('saves with a revision and the next save needs the new one', async () => {
    const { api } = setup();
    const first = await loadActions(api);
    expect(first.data.shortcuts).toEqual([]);
    const saved = await saveActions(api, { ...first.data, shortcuts: [keysShortcut('Mute')] }, first.revision);
    expect(saved.revision).not.toBe(first.revision);
    expect(saved.data.shortcuts[0]).toMatchObject({ id: 'sc_mute', kind: 'keys', value: 'F13' });
    await expect(saveActions(api, { ...first.data, shortcuts: [] }, first.revision)).rejects.toBeInstanceOf(RevisionConflictError);
    expect((await loadActions(api)).data.shortcuts).toHaveLength(1);
  });

  it('tests a saved shortcut over the hub the way a tap does, and reports the refusal code', async () => {
    const { api, hub, mock } = setup();
    const file = await loadActions(api);
    await saveActions(api, { ...file.data, shortcuts: [keysShortcut('Mute')] }, file.revision);
    expect(await testShortcut(hub, 'sc_mute')).toEqual({ ok: true });
    expect(mock.automation.ran).toEqual(['sc_mute']);
    expect(await testShortcut(hub, 'sc_denied')).toMatchObject({ ok: false, code: 'not_allowed' });
    expect(await testShortcut(hub, 'sc_missing')).toMatchObject({ ok: false, code: 'unknown_action' });
  });

  it('sends the number for a number shortcut', async () => {
    const { api, hub } = setup();
    const file = await loadActions(api);
    await saveActions(api, { ...file.data, shortcuts: [keysShortcut('Mute')] }, file.revision);
    expect(await testShortcut(hub, 'sc_mute', 40)).toEqual({ ok: true });
  });
});

describe('rules', () => {
  it('saves a rule, tests it and pauses every rule for an hour', async () => {
    const { api, hub } = setup(5_000);
    const file = await loadRules(api);
    const rule = newRule([]);
    const saved = await saveRules(api, { ...file.data, rules: [rule] }, file.revision);
    expect(saved.data.rules[0]?.id).toBe(rule.id);
    expect((await testRule(api, rule.id)).conditions).toEqual([true, null]);
    await expect(testRule(api, 'rule_9')).rejects.toBeInstanceOf(ApiError);

    const seen: unknown[] = [];
    const stop = hub.watch('rules.state', (v) => seen.push(parseRulesState(v.data)));
    await new Promise((r) => setTimeout(r, 5));
    await pauseRules(api, 60);
    await new Promise((r) => setTimeout(r, 5));
    expect(seen.at(-1)).toMatchObject({ paused: true, pausedUntil: 5_000 + 3_600_000 });
    await pauseRules(api, 0);
    await new Promise((r) => setTimeout(r, 5));
    expect(seen.at(-1)).toMatchObject({ paused: false, pausedUntil: null });
    stop();
  });
});

describe('webhooks', () => {
  it('lists received values, changes the settings and returns a new key once', async () => {
    const { api, mock } = setup();
    mock.automation.push('build', 'ok', 10);
    const state = await loadWebhooks(api);
    expect(state.values).toEqual([{ key: 'build', value: 'ok', updatedAt: 10 }]);
    expect(state.keySet).toBe(false);
    expect((await setWebhook(api, { requireKey: true })).requireKey).toBe(true);
    expect((await setWebhook(api, { lanEnabled: true })).lanEnabled).toBe(true);
    expect(await createWebhookKey(api)).toMatch(/^wh_/);
    const after = await loadWebhooks(api);
    expect(after.keySet).toBe(true);
    expect(JSON.stringify(after)).not.toContain('wh_demo');
  });
});

describe('plugins', () => {
  it('installs switched off, enables only the reviewed hash, then turns off and removes', async () => {
    const { api } = setup();
    await expect(installPlugin(api, 'C:\\nothing')).rejects.toMatchObject({ status: 422 });
    const outcome = await installPlugin(api, 'C:\\plugins\\obs');
    expect(outcome).toMatchObject({ id: 'obs', updated: false });
    let list = await loadPlugins(api);
    const obs = list.plugins[0]!;
    expect(obs).toMatchObject({ id: 'obs', enabled: false, approved: false, runsCode: true });
    await expect(enablePlugin(api, 'obs', 'sha256:other')).rejects.toMatchObject({ status: 409 });
    const enabled = await enablePlugin(api, 'obs', obs.hash);
    expect(enabled).toMatchObject({ enabled: true, approved: true });
    list = await loadPlugins(api);
    expect(list.plugins[0]).toMatchObject({ enabled: true, running: true });
    await disablePlugin(api, 'obs');
    expect((await loadPlugins(api)).plugins[0]?.enabled).toBe(false);
    await removePlugin(api, 'obs');
    expect((await loadPlugins(api)).plugins).toEqual([]);
    await expect(removePlugin(api, 'obs')).rejects.toMatchObject({ status: 404 });
  });

  it('shows what an update adds and installs from a zip', async () => {
    const { api } = setup();
    await installPluginZip(api, new Blob([new Uint8Array(10)], { type: 'application/zip' }));
    const update = await installPluginZip(api, new Blob([new Uint8Array(10)]));
    expect(update).toMatchObject({ updated: true, diff: { addedHosts: ['example.com:443'] } });
    await expect(installPluginZip(api, new Blob([]))).rejects.toMatchObject({ status: 422 });
    expect((await loadPlugins(api)).plugins).toHaveLength(1);
  });
});

describe('appearance, themes and fonts', () => {
  it('loads the sections', async () => {
    const { api } = setup();
    expect((await loadAppearance(api)).data.profile).toEqual({});
    expect((await loadThemes(api)).data.themes).toEqual([]);
  });
  it('uploads and removes a font as raw bytes', async () => {
    const { api } = setup();
    await uploadFont(api, 'Fira Sans', new Blob([new Uint8Array(100)], { type: 'font/woff2' }));
    expect(await loadFonts(api)).toEqual([{ id: 'Fira Sans', family: 'Fira Sans', bytes: 100 }]);
    await expect(uploadFont(api, 'Empty', new Blob([]))).rejects.toMatchObject({ code: 'invalid_font' });
    await deleteFont(api, 'Fira Sans');
    expect(await loadFonts(api)).toEqual([]);
  });
});
