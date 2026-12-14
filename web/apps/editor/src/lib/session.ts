import {
  AgentUnavailableError,
  UnauthorizedError,
  type ApiClient,
  type SessionInfo
} from './api';

const MAX_TOKEN_LENGTH = 256;

/** Reads the one-time key from `#t=<token>` (BLUEPRINT.md 10.3). Returns null when absent or malformed. */
export function tokenFromHash(hash: string): string | null {
  const raw = hash.startsWith('#') ? hash.slice(1) : hash;
  for (const part of raw.split('&')) {
    if (!part.startsWith('t=')) continue;
    let value: string;
    try {
      value = decodeURIComponent(part.slice(2));
    } catch {
      return null;
    }
    return value.length > 0 && value.length <= MAX_TOKEN_LENGTH ? value : null;
  }
  return null;
}

export type BootResult =
  | { status: 'ready'; session: SessionInfo }
  | { status: 'unauthorized' }
  | { status: 'unavailable'; reason: string };

export interface BootDeps {
  api: ApiClient;
  hash: string;
  /** Removes the fragment from the address bar so the key does not stay in history or screenshots. */
  clearFragment: () => void;
}

/**
 * Local session bootstrap: if the link carries a key, remove it from the URL first, post it once
 * to /api/session, then ask the agent who we are.
 */
export async function bootstrapSession({ api, hash, clearFragment }: BootDeps): Promise<BootResult> {
  const token = tokenFromHash(hash);
  if (token !== null) clearFragment();
  try {
    if (token !== null) await api.startSession(token);
    const session = await api.getSession();
    return { status: 'ready', session };
  } catch (error) {
    if (error instanceof UnauthorizedError) return { status: 'unauthorized' };
    if (error instanceof AgentUnavailableError) return { status: 'unavailable', reason: error.message };
    return { status: 'unavailable', reason: error instanceof Error ? error.message : 'Unknown error' };
  }
}
