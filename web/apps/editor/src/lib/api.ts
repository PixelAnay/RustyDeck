// Typed client for the agent's local editor API (BLUEPRINT.md 10.3, 11.4, 14.1).
// The client takes a fetch function so tests and the demo mode can replace the network.
import {
  parseDevice,
  parseDevices,
  parsePairingStart,
  parsePairingStatus,
  parseWifi,
  type PairKind,
  type PairedDevice,
  type PairingStart,
  type PairingStatus,
  type WifiStatus,
  type WifiUpdate
} from './pairing';

export type FetchFn = (input: string, init?: RequestInit) => Promise<Response>;

export interface SessionInfo {
  authenticated: boolean;
  agentVersion: string;
  /** True when the answer comes from the built-in demo agent, not a real one. */
  demo: boolean;
}

/** A config section as the agent stores it: contents plus the revision they came from. */
export interface Versioned<T> {
  revision: string;
  data: T;
}

export interface LayoutFile {
  schema: number;
  home?: string;
  pages: { id: string; title: string }[];
}

export class ApiError extends Error {
  readonly status: number;
  /** Stable machine code from the agent's error body, for example apk_missing. */
  readonly code: string | null;
  /** The parsed error body, for extra fields such as reason, state or retryAfterSecs. */
  readonly body: Record<string, unknown> | null;
  constructor(message: string, status: number, code: string | null = null, body: Record<string, unknown> | null = null) {
    super(message);
    this.name = 'ApiError';
    this.status = status;
    this.code = code;
    this.body = body;
  }
}

/** Codes look like apk_missing. Older endpoints send a sentence in the same field, which is not a code. */
const CODE_PATTERN = /^[a-z][a-z0-9_]*$/;

function errorCode(body: unknown): string | null {
  return isRecord(body) && typeof body.error === 'string' && CODE_PATTERN.test(body.error) ? body.error : null;
}

export interface OnboardingStatus {
  /** The app package the agent can install is present. */
  apkAvailable: boolean;
}

/** The agent could not be reached (network failure or a gateway error from the dev proxy). */
export class AgentUnavailableError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'AgentUnavailableError';
  }
}

/** 401 or 403: there is no valid local session. */
export class UnauthorizedError extends Error {
  constructor(message: string) {
    super(message);
    this.name = 'UnauthorizedError';
  }
}

/** 409: the file changed since the editor read it. `current` holds the agent's latest copy when sent. */
export class RevisionConflictError<T = unknown> extends Error {
  readonly current: Versioned<T> | null;
  /** The raw error body, for endpoints that use 409 for something other than a revision. */
  readonly body: Record<string, unknown> | null;
  constructor(message: string, current: Versioned<T> | null, body: Record<string, unknown> | null = null) {
    super(message);
    this.body = body;
    this.name = 'RevisionConflictError';
    this.current = current;
  }
}

const SECTION_PATTERN = /^[a-z0-9][a-z0-9_-]*(\/[a-z0-9][a-z0-9_-]*)*$/;

export function isValidSection(section: string): boolean {
  return SECTION_PATTERN.test(section);
}

/** Revisions go on the wire as a quoted entity tag, as If-Match expects. */
export function toEtag(revision: string): string {
  return `"${revision.replace(/"/g, '')}"`;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value);
}

function parseVersioned<T>(body: unknown): Versioned<T> | null {
  if (!isRecord(body) || typeof body.revision !== 'string' || !('data' in body)) return null;
  return { revision: body.revision, data: body.data as T };
}

function parseSession(body: unknown): SessionInfo | null {
  if (!isRecord(body)) return null;
  if (typeof body.authenticated !== 'boolean' || typeof body.agentVersion !== 'string') return null;
  return { authenticated: body.authenticated, agentVersion: body.agentVersion, demo: body.demo === true };
}

export class ApiClient {
  private readonly fetchFn: FetchFn;
  private readonly base: string;

  constructor(fetchFn: FetchFn, base = '') {
    this.fetchFn = fetchFn;
    this.base = base;
  }

  /** GET /api/session: who the agent thinks this browser is. */
  async getSession(): Promise<SessionInfo> {
    const body = await this.requestJson('GET', '/api/session');
    const session = parseSession(body);
    if (!session) throw new ApiError('Unreadable session response', 200);
    if (!session.authenticated) throw new UnauthorizedError('Session is not authenticated');
    return session;
  }

  /** POST /api/session: trades the one-time local token for the HttpOnly session cookie. */
  async startSession(token: string): Promise<void> {
    await this.requestJson('POST', '/api/session', { token });
  }

  async getConfig<T>(section: string): Promise<Versioned<T>> {
    const body = await this.requestJson('GET', this.configPath(section));
    const parsed = parseVersioned<T>(body);
    if (!parsed) throw new ApiError('Unreadable config response', 200);
    return parsed;
  }

  /**
   * PUT /api/config/<section> with If-Match set to the revision the edit started from.
   * A 409 raises RevisionConflictError; the caller reloads the section (BLUEPRINT.md 11.4).
   */
  async putConfig<T>(section: string, data: T, revision: string): Promise<Versioned<T>> {
    const body = await this.requestJson('PUT', this.configPath(section), data, { 'If-Match': toEtag(revision) });
    const parsed = parseVersioned<T>(body);
    if (!parsed) throw new ApiError('Unreadable config response', 200);
    return parsed;
  }

  /** GET /api/onboarding/status (BLUEPRINT.md 14.3). */
  async getOnboardingStatus(): Promise<OnboardingStatus> {
    const body = await this.requestJson('GET', '/api/onboarding/status');
    if (!isRecord(body) || typeof body.apkAvailable !== 'boolean') throw new ApiError('Unreadable onboarding status', 200);
    return { apkAvailable: body.apkAvailable };
  }

  /**
   * POST /api/onboarding/install-app. Sends the phone serial and nothing else: the agent owns the package path.
   * Failures are ApiError with code (apk_missing, device_not_ready, install_failed, ...).
   */
  async installApp(serial: string): Promise<void> {
    await this.requestJson('POST', '/api/onboarding/install-app', { serial });
  }

  // ---- Devices, pairing and Wi-Fi (docs/pairing-api.md) ----
  // These endpoints answer 409 for "port in use". That is not a revision conflict, so it becomes an ApiError.

  /** GET /api/devices. */
  async getDevices(): Promise<PairedDevice[]> {
    const list = parseDevices(await this.requestPlain('GET', '/api/devices'));
    if (!list) throw new ApiError('Unreadable device list', 200);
    return list;
  }

  /** POST /api/devices/{id}/rename. The name is 1 to 40 characters. */
  renameDevice(id: string, name: string): Promise<PairedDevice> {
    return this.deviceReply('rename', id, { name });
  }

  /** POST /api/devices/{id}/block. `false` unblocks. */
  blockDevice(id: string, blocked: boolean): Promise<PairedDevice> {
    return this.deviceReply('block', id, { blocked });
  }

  /** POST /api/devices/{id}/revoke. The device has to be paired again. */
  async revokeDevice(id: string): Promise<void> {
    await this.requestPlain('POST', this.devicePath(id, 'revoke'));
  }

  /** POST /api/devices/{id}/layout. A null profile means the default layout. */
  setDeviceLayout(id: string, profile: string | null): Promise<PairedDevice> {
    return this.deviceReply('layout', id, { profile });
  }

  /** POST /api/pairing/start. Starting a second pairing replaces the first and turns Wi-Fi on. */
  async startPairing(kind: PairKind): Promise<PairingStart> {
    const start = parsePairingStart(await this.requestPlain('POST', '/api/pairing/start', { kind }));
    if (!start) throw new ApiError('Unreadable pairing response', 200);
    return start;
  }

  /** GET /api/pairing/status. */
  async getPairingStatus(): Promise<PairingStatus> {
    return this.pairingStatus(await this.requestPlain('GET', '/api/pairing/status'));
  }

  /** POST /api/pairing/cancel. */
  async cancelPairing(): Promise<PairingStatus> {
    return this.pairingStatus(await this.requestPlain('POST', '/api/pairing/cancel'));
  }

  /** GET /api/wifi. */
  async getWifi(): Promise<WifiStatus> {
    return this.wifiStatus(await this.requestPlain('GET', '/api/wifi'));
  }

  /** POST /api/wifi. Every field is optional; the agent keeps what is not sent. */
  async setWifi(update: WifiUpdate): Promise<WifiStatus> {
    return this.wifiStatus(await this.requestPlain('POST', '/api/wifi', update));
  }

  private pairingStatus(body: unknown): PairingStatus {
    const status = parsePairingStatus(body);
    if (!status) throw new ApiError('Unreadable pairing status', 200);
    return status;
  }

  private wifiStatus(body: unknown): WifiStatus {
    const status = parseWifi(body);
    if (!status) throw new ApiError('Unreadable Wi-Fi status', 200);
    return status;
  }

  private devicePath(id: string, action: string): string {
    return `/api/devices/${encodeURIComponent(id)}/${action}`;
  }

  private async deviceReply(action: string, id: string, body: unknown): Promise<PairedDevice> {
    const device = parseDevice(await this.requestPlain('POST', this.devicePath(id, action), body));
    if (!device) throw new ApiError('Unreadable device response', 200);
    return device;
  }

  /** A JSON call to any agent route that is not a config section. Conflicts become ApiError (409). */
  send(method: string, path: string, body?: unknown): Promise<unknown> {
    return this.requestPlain(method, path, body);
  }

  private async requestPlain(method: string, path: string, body?: unknown): Promise<unknown> {
    try {
      return await this.requestJson(method, path, body);
    } catch (error) {
      if (error instanceof RevisionConflictError) throw new ApiError('Agent answered 409', 409, null, error.body);
      throw error;
    }
  }

  private configPath(section: string): string {
    if (!isValidSection(section)) throw new ApiError(`Invalid config section "${section}"`, 400);
    return '/api/config/' + section.split('/').map(encodeURIComponent).join('/');
  }

  private async requestJson(
    method: string,
    path: string,
    body?: unknown,
    extraHeaders: Record<string, string> = {}
  ): Promise<unknown> {
    const headers: Record<string, string> = { Accept: 'application/json', ...extraHeaders };
    const init: RequestInit = { method, headers, credentials: 'same-origin' };
    if (body instanceof Blob) {
      headers['Content-Type'] = body.type || 'application/octet-stream';
      init.body = body;
    } else if (body !== undefined) {
      headers['Content-Type'] = 'application/json';
      init.body = JSON.stringify(body);
    }

    let response: Response;
    try {
      response = await this.fetchFn(this.base + path, init);
    } catch (error) {
      throw new AgentUnavailableError(error instanceof Error ? error.message : 'Network error');
    }

    const parsed = await readBody(response);

    if (response.ok) return parsed;
    const code = errorCode(parsed);
    // A 403 that names not_allowed is the agent refusing one action, not an ended session.
    if (response.status === 401 || (response.status === 403 && code !== 'not_allowed')) {
      throw new UnauthorizedError(`Agent answered ${response.status}`);
    }
    if (code !== null) {
      throw new ApiError(`Agent answered ${response.status} (${code})`, response.status, code, parsed as Record<string, unknown>);
    }
    if (response.status === 409) {
      throw new RevisionConflictError('Revision conflict', parseVersioned(parsed), isRecord(parsed) ? parsed : null);
    }
    if (response.status === 502 || response.status === 503 || response.status === 504) {
      throw new AgentUnavailableError(`Agent answered ${response.status}`);
    }
    throw new ApiError(`Agent answered ${response.status}`, response.status, null, isRecord(parsed) ? parsed : null);
  }
}

async function readBody(response: Response): Promise<unknown> {
  const text = await response.text();
  if (text === '') return null;
  try {
    return JSON.parse(text) as unknown;
  } catch {
    // A non-JSON body (an HTML error page from a proxy) is treated as no body.
    return null;
  }
}
