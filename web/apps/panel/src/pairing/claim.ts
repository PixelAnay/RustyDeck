// Browser pairing against the agent's Wi-Fi listener (docs/pairing-api.md, `POST /pair/claim`).
// The agent answers with `Set-Cookie: __Host-rd-browser` (HttpOnly). The panel never reads or stores it.
import { normalizeCode } from './code';

export type ClaimError =
  | 'invalid_code'
  | 'expired'
  | 'locked'
  | 'rate_limited'
  | 'unavailable'
  | 'bad_request'
  /** The address answered but has no pairing endpoint (for example the local editor address). */
  | 'not_here'
  | 'network'
  | 'unknown';

export type ClaimResult =
  | { ok: true; name: string; checkCode: string | null }
  | { ok: false; error: ClaimError; retryAfterSec?: number };

type Fetch = (input: string, init?: RequestInit) => Promise<Response>;

const KNOWN: ReadonlySet<string> = new Set(['invalid_code', 'expired', 'locked', 'rate_limited', 'unavailable', 'bad_request']);

/** "Chrome on Windows". At most 40 characters, which is the agent's limit for a device name. */
export function browserDeviceName(ua: string = typeof navigator === 'undefined' ? '' : navigator.userAgent): string {
  const browser = /Edg\//.test(ua) ? 'Edge' : /OPR\//.test(ua) ? 'Opera' : /Firefox\//.test(ua) ? 'Firefox' : /Chrome\/|CriOS\//.test(ua) ? 'Chrome' : /Safari\//.test(ua) ? 'Safari' : 'Browser';
  const os = /Android/.test(ua) ? 'Android' : /iPhone|iPad|iPod/.test(ua) ? 'iOS' : /Windows/.test(ua) ? 'Windows' : /Mac OS X/.test(ua) ? 'macOS' : /CrOS/.test(ua) ? 'ChromeOS' : /Linux/.test(ua) ? 'Linux' : '';
  return (os ? `${browser} on ${os}` : browser).slice(0, 40);
}

function retryAfter(res: Response): number | undefined {
  const n = Number.parseInt(res.headers.get('Retry-After') ?? '', 10);
  return Number.isFinite(n) && n > 0 ? Math.min(n, 3600) : undefined;
}

export async function claimPairing(rawCode: string, opts: { deviceName?: string; fetchFn?: Fetch; base?: string } = {}): Promise<ClaimResult> {
  const doFetch: Fetch = opts.fetchFn ?? ((input, init) => fetch(input, init));
  let res: Response;
  try {
    res = await doFetch(`${opts.base ?? ''}/pair/claim`, {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code: normalizeCode(rawCode), deviceName: opts.deviceName ?? browserDeviceName(), kind: 'browser' }),
      credentials: 'same-origin',
      cache: 'no-store'
    });
  } catch {
    return { ok: false, error: 'network' };
  }

  if (res.ok) {
    try {
      const body = (await res.json()) as { name?: unknown; checkCode?: unknown };
      return { ok: true, name: typeof body.name === 'string' ? body.name : '', checkCode: typeof body.checkCode === 'string' ? body.checkCode : null };
    } catch {
      // The cookie is set by the headers, so a body we cannot read does not undo the pairing.
      return { ok: true, name: '', checkCode: null };
    }
  }

  let code = '';
  try {
    const body = (await res.json()) as { error?: { code?: unknown } };
    if (typeof body.error?.code === 'string') code = body.error.code;
  } catch {
    // Not JSON: fall back to the status below.
  }
  const wait = retryAfter(res);
  if (KNOWN.has(code)) {
    const error = code as ClaimError;
    return wait !== undefined && (error === 'locked' || error === 'rate_limited') ? { ok: false, error, retryAfterSec: wait } : { ok: false, error };
  }
  if (res.status === 404 || res.status === 405) return { ok: false, error: 'not_here' };
  if (res.status === 429) return wait !== undefined ? { ok: false, error: 'rate_limited', retryAfterSec: wait } : { ok: false, error: 'rate_limited' };
  return { ok: false, error: 'unknown' };
}

/**
 * True when the agent answers `GET /healthz` at this origin. A WebSocket that refuses to open while the agent
 * answers HTTP means the browser is not (or no longer) paired, which a closed socket alone cannot tell.
 */
export async function agentReachable(opts: { fetchFn?: Fetch; base?: string; timeoutMs?: number } = {}): Promise<boolean> {
  const doFetch: Fetch = opts.fetchFn ?? ((input, init) => fetch(input, init));
  const ctl = typeof AbortController === 'undefined' ? null : new AbortController();
  const timer = ctl ? setTimeout(() => ctl.abort(), opts.timeoutMs ?? 3000) : undefined;
  try {
    const res = await doFetch(`${opts.base ?? ''}/healthz`, { cache: 'no-store', ...(ctl ? { signal: ctl.signal } : {}) });
    return res.ok;
  } catch {
    return false;
  } finally {
    clearTimeout(timer);
  }
}
