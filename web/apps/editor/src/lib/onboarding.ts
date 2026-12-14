// The logic behind the first-run flow (BLUEPRINT.md 14.3): reading the flag, the app install result, and the
// finish step that writes the chosen starter layout and sets `onboarded`.
import { ApiClient, ApiError, AgentUnavailableError, RevisionConflictError, UnauthorizedError, type Versioned } from './api';
import { t, type MessageKey } from './i18n';
import { addPage, parseLayout, serializeLayout } from './layout';
import { findTemplate, type PageTemplate } from './templates';

/** The three looks offered in the flow. Each needs no setup. "Start empty" is not a template. */
export const STARTER_IDS = ['home', 'system', 'clock'] as const;

export function starters(): PageTemplate[] {
  return STARTER_IDS.map((id) => findTemplate(id)).filter((tpl): tpl is PageTemplate => tpl !== undefined);
}

interface SettingsFile {
  onboarded?: unknown;
  [key: string]: unknown;
}

/** True once the user finished or skipped the flow. A missing flag counts as not done. */
export async function readOnboarded(api: ApiClient): Promise<boolean> {
  const settings = await api.getConfig<SettingsFile>('settings');
  return settings.data.onboarded === true;
}

async function withRetryOnConflict<T>(run: () => Promise<T>): Promise<T> {
  try {
    return await run();
  } catch (error) {
    if (error instanceof RevisionConflictError) return run();
    throw error;
  }
}

/** Adds the template as a page and makes it the home page. Existing pages stay. */
async function applyStarter(api: ApiClient, template: PageTemplate): Promise<void> {
  await withRetryOnConflict(async () => {
    const current: Versioned<unknown> = await api.getConfig<unknown>('layouts/default');
    const doc = parseLayout(current.data);
    const { doc: next, pageId } = addPage(doc, t(template.title), template.widgets);
    const withHome = { ...next, extra: { ...next.extra, home: pageId } };
    await api.putConfig('layouts/default', serializeLayout(withHome), current.revision);
  });
}

async function markOnboarded(api: ApiClient): Promise<void> {
  await withRetryOnConflict(async () => {
    const current = await api.getConfig<SettingsFile>('settings');
    await api.putConfig('settings', { ...current.data, onboarded: true }, current.revision);
  });
}

/**
 * Ends the flow. With a template the page is written first, so a failure there leaves the flag unset and the
 * flow can run again. With `null` (start empty, or skip) only the flag is written.
 */
export async function finishOnboarding(api: ApiClient, template: PageTemplate | null): Promise<void> {
  if (template && template.widgets.length > 0) await applyStarter(api, template);
  await markOnboarded(api);
}

export interface FailureText {
  key: MessageKey;
  params: Record<string, string | number>;
}

const INSTALL_REASONS: Record<string, MessageKey> = {
  INSTALL_FAILED_USER_RESTRICTED: 'install.reason.restricted',
  INSTALL_FAILED_VERSION_DOWNGRADE: 'install.reason.downgrade',
  INSTALL_FAILED_INSUFFICIENT_STORAGE: 'install.reason.storage',
  INSTALL_FAILED_OLDER_SDK: 'install.reason.oldSdk',
  INSTALL_FAILED_UPDATE_INCOMPATIBLE: 'install.reason.incompatible',
  unauthorized: 'install.reason.unauthorized',
  offline: 'install.reason.offline',
  device_not_found: 'install.reason.gone'
};

/** Plain words and a next action for every way the install can fail. */
export function installFailure(error: unknown): FailureText {
  if (error instanceof ApiError && error.code !== null) {
    const body = error.body ?? {};
    switch (error.code) {
      case 'apk_missing':
        return { key: 'install.err.apk_missing', params: {} };
      case 'adb_missing':
        return { key: 'install.err.adb_missing', params: {} };
      case 'device_not_ready':
        return { key: 'install.err.device_not_ready', params: {} };
      case 'unknown_device':
        return { key: 'install.err.unknown_device', params: {} };
      case 'busy':
        return { key: 'install.err.busy', params: {} };
      case 'install_timeout':
        return { key: 'install.err.timeout', params: {} };
      case 'rate_limited': {
        const wait = typeof body.retryAfterSecs === 'number' ? body.retryAfterSecs : 60;
        return { key: 'install.err.rate_limited', params: { secs: wait } };
      }
      case 'install_failed': {
        const reason = typeof body.reason === 'string' ? body.reason : '';
        const known = INSTALL_REASONS[reason];
        return known ? { key: known, params: {} } : { key: 'install.err.refused', params: { reason: reason || 'unknown' } };
      }
      case 'onboarding_unavailable':
        return { key: 'install.err.unavailable', params: {} };
      default:
        return { key: 'install.err.generic', params: { code: error.code } };
    }
  }
  if (error instanceof AgentUnavailableError) return { key: 'api.unavailable', params: {} };
  if (error instanceof UnauthorizedError) return { key: 'api.unauthorized', params: {} };
  return { key: 'install.err.generic', params: { code: 'unknown' } };
}

/** The same for the finish step. */
export function finishFailure(error: unknown): FailureText {
  if (error instanceof RevisionConflictError) return { key: 'api.conflict', params: {} };
  if (error instanceof AgentUnavailableError) return { key: 'api.unavailable', params: {} };
  if (error instanceof UnauthorizedError) return { key: 'api.unauthorized', params: {} };
  if (error instanceof ApiError) return { key: 'api.failed', params: { status: error.status } };
  return { key: 'api.badResponse', params: {} };
}
