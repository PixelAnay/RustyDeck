// Calls for the shortcut, rule, webhook, plugin and appearance screens. Routes follow the agent:
// docs/topics-m6.md (actions), docs/topics-m7.md (rules and webhooks) and crates/rustydeck-agent/src/plugins_api.rs.
// Fonts have no agent route yet: see the note above `loadFonts`.
import { ApiError, type ApiClient, type Versioned } from './api';
import type { HubClient } from './hub';
import { parseActions, serializeActions, toTestResult, type ActionsFile, type TestResult } from './shortcuts';
import { parseRules, parseRuleTest, serializeRules, type RulesFile, type RuleTestResult } from './rules';
import { parseWebhooks, type WebhookState } from './webhooks';
import { parseInstallOutcome, parsePluginList, parseReview, type InstallOutcome, type Plugin, type PluginList } from './plugins';
import { parseAppearance, parseFonts, parseThemes, type AppearanceFile, type FontEntry, type ThemesFile } from './appearance';

async function section<T>(api: ApiClient, name: string, parse: (d: unknown) => T): Promise<Versioned<T>> {
  const got = await api.getConfig<unknown>(name);
  return { revision: got.revision, data: parse(got.data) };
}

export const loadActions = (api: ApiClient): Promise<Versioned<ActionsFile>> => section(api, 'actions', parseActions);
export async function saveActions(api: ApiClient, file: ActionsFile, revision: string): Promise<Versioned<ActionsFile>> {
  const saved = await api.putConfig<unknown>('actions', serializeActions(file), revision);
  return { revision: saved.revision, data: parseActions(saved.data) };
}

export const loadRules = (api: ApiClient): Promise<Versioned<RulesFile>> => section(api, 'rules', parseRules);
export async function saveRules(api: ApiClient, file: RulesFile, revision: string): Promise<Versioned<RulesFile>> {
  const saved = await api.putConfig<unknown>('rules', serializeRules(file), revision);
  return { revision: saved.revision, data: parseRules(saved.data) };
}

export const loadAppearance = (api: ApiClient): Promise<Versioned<AppearanceFile>> => section(api, 'appearance', parseAppearance);
export const saveAppearance = (api: ApiClient, data: AppearanceFile, revision: string): Promise<Versioned<AppearanceFile>> =>
  api.putConfig<AppearanceFile>('appearance', data, revision);

export const loadThemes = (api: ApiClient): Promise<Versioned<ThemesFile>> => section(api, 'themes', parseThemes);
export const saveThemes = (api: ApiClient, data: ThemesFile, revision: string): Promise<Versioned<ThemesFile>> =>
  api.putConfig<ThemesFile>('themes', data, revision);

/**
 * Runs a saved shortcut on this computer now, the way a tap on the phone does: the hub's `act` message with the
 * shortcut id (docs/topics-m6.md). A number shortcut gets `{ value }`. The agent answers with a code when it refuses.
 */
export async function testShortcut(hub: HubClient, id: string, value?: number): Promise<TestResult> {
  return toTestResult(await hub.act(id, value === undefined ? undefined : { value }));
}

/**
 * POST /api/rules/<id>/test: which of the saved rule's conditions hold right now. Nothing is run
 * (the agent can also run the actions once when sent `{ run: true }`; the editor does not ask for that).
 */
export async function testRule(api: ApiClient, id: string): Promise<RuleTestResult> {
  const result = parseRuleTest(await api.send('POST', `/api/rules/${encodeURIComponent(id)}/test`, {}));
  if (!result) throw new ApiError('Unreadable rule test', 200);
  return result;
}

/** POST /api/rules/pause with minutes (0 resumes). The agent answers `ok`; the new state arrives on `rules.state`. */
export async function pauseRules(api: ApiClient, minutes: number): Promise<void> {
  await api.send('POST', '/api/rules/pause', { minutes });
}

export async function loadWebhooks(api: ApiClient): Promise<WebhookState> {
  const state = parseWebhooks(await api.send('GET', '/api/webhooks'));
  if (!state) throw new ApiError('Unreadable webhook state', 200);
  return state;
}

/** PUT /api/webhooks with the fields to change. */
export async function setWebhook(api: ApiClient, change: { requireKey?: boolean; lanEnabled?: boolean }): Promise<WebhookState> {
  const state = parseWebhooks(await api.send('PUT', '/api/webhooks', change));
  if (!state) throw new ApiError('Unreadable webhook state', 200);
  return state;
}

/** POST /api/webhooks/key: creates or replaces the key. The agent returns it once; it is never stored by the editor. */
export async function createWebhookKey(api: ApiClient): Promise<string> {
  const body = await api.send('POST', '/api/webhooks/key');
  const key = typeof body === 'object' && body !== null ? (body as Record<string, unknown>).key : undefined;
  if (typeof key !== 'string' || key === '') throw new ApiError('Unreadable webhook key', 200);
  return key;
}

export async function loadPlugins(api: ApiClient): Promise<PluginList> {
  const list = parsePluginList(await api.send('GET', '/api/plugins'));
  if (!list) throw new ApiError('Unreadable plugin list', 200);
  return list;
}

async function outcomeOf(body: unknown): Promise<InstallOutcome> {
  const outcome = parseInstallOutcome(body);
  if (!outcome) throw new ApiError('Unreadable install answer', 200);
  return outcome;
}

/** POST /api/plugins/install with a folder path on this computer. The plugin arrives switched off. */
export async function installPlugin(api: ApiClient, path: string): Promise<InstallOutcome> {
  return outcomeOf(await api.send('POST', '/api/plugins/install', { path }));
}

/** POST /api/plugins/install-zip with the bytes of a .zip file (up to 25 MB). The plugin arrives switched off. */
export async function installPluginZip(api: ApiClient, file: Blob): Promise<InstallOutcome> {
  return outcomeOf(await api.send('POST', '/api/plugins/install-zip', file.type === '' ? new Blob([file], { type: 'application/zip' }) : file));
}

/** Enabling approves exactly the hash the review showed. A changed hash makes the agent answer 409. */
export async function enablePlugin(api: ApiClient, id: string, hash: string): Promise<Plugin> {
  const review = parseReview(await api.send('POST', `/api/plugins/${encodeURIComponent(id)}/enable`, { hash }));
  if (!review) throw new ApiError('Unreadable plugin review', 200);
  return review;
}

export async function disablePlugin(api: ApiClient, id: string): Promise<void> {
  await api.send('POST', `/api/plugins/${encodeURIComponent(id)}/disable`);
}

/** DELETE /api/plugins/<id>. */
export async function removePlugin(api: ApiClient, id: string): Promise<void> {
  await api.send('DELETE', `/api/plugins/${encodeURIComponent(id)}`);
}

/**
 * Fonts: the agent has no font route yet (BLUEPRINT.md 14.3 plans GET /asset/font/<id>). These calls follow the
 * shape the editor expects and work against the demo agent. Against an agent without the route the list reads as
 * empty and an upload reports the agent's refusal.
 */
export async function loadFonts(api: ApiClient): Promise<FontEntry[]> {
  const fonts = parseFonts(await api.send('GET', '/api/fonts'));
  if (!fonts) throw new ApiError('Unreadable font list', 200);
  return fonts;
}

/** POST /api/fonts/<family> with the font bytes. */
export async function uploadFont(api: ApiClient, family: string, file: Blob): Promise<void> {
  await api.send('POST', `/api/fonts/${encodeURIComponent(family)}`, file);
}

export async function deleteFont(api: ApiClient, id: string): Promise<void> {
  await api.send('POST', `/api/fonts/${encodeURIComponent(id)}/delete`);
}
