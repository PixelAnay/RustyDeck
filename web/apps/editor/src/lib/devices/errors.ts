// Turns an API failure into one sentence for the Devices screen: what failed, and what to try.
import { AgentUnavailableError, ApiError, UnauthorizedError } from '../api';
import { t } from '../i18n';

/** The short reason: the agent is away, the session ended, or the status the agent answered with. */
export function reasonOf(error: unknown): string {
  if (error instanceof AgentUnavailableError) return t('api.unavailable');
  if (error instanceof UnauthorizedError) return t('api.unauthorized');
  if (error instanceof ApiError) return error.status === 200 ? t('api.badResponse') : t('api.failed', { status: error.status });
  return t('api.unavailable');
}

/** A failed rename, block, revoke or layout change. */
export function deviceErrorText(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 400) return t('devices.err.bad');
    if (error.status === 404) return t('devices.err.gone');
    if (error.status === 503) return t('devices.err.service');
  }
  return t('devices.err.generic', { reason: reasonOf(error) });
}

/** A failed Wi-Fi change. 409 means another program holds the port. */
export function wifiErrorText(error: unknown): string {
  if (error instanceof ApiError) {
    if (error.status === 409) return t('wifi.err.port');
    if (error.status === 400) return t('devices.err.bad');
    if (error.status === 503) return t('devices.err.service');
  }
  return t('wifi.err.generic', { reason: reasonOf(error) });
}
