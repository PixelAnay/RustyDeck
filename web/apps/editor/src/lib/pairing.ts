// Shapes, readers and small helpers for the pairing and devices API (docs/pairing-api.md).
// Readers return null for a payload that is not well formed, so the UI never shows half a record.
import type { MessageKey } from './i18n';

export const PAIRED_TOPIC = 'devices.paired';

export type DeviceKind = 'android' | 'browser' | 'other';
export type PairKind = 'android' | 'browser';

export interface PairedDevice {
  id: string;
  name: string;
  kind: DeviceKind;
  created: number;
  /** Unix ms of the last connection. Null until the device connected once. */
  lastSeen: number | null;
  blocked: boolean;
  layoutProfile: string | null;
  online: boolean;
  info: { model?: string; os?: string; app?: string; locale?: string };
}

export interface PairingStart {
  kind: PairKind;
  /** Human code, `ABCD-EFGH`. */
  code: string;
  expiresAt: number;
  expiresInSecs: number;
  attempts: number;
  /** Certificate check code, `AB12 CD34`. The phone shows the same one after pairing. */
  checkCode: string;
  fingerprint: string;
  port: number;
  hosts: string[];
  name: string;
  /** The text the QR code carries. Empty for a browser pairing. */
  qr: string;
  link: string;
  /** Address to open on the other device (browser pairing only). */
  url: string | null;
}

export type PairingResult =
  | { state: 'claimed'; deviceId: string; name: string }
  | { state: 'cancelled' }
  | { state: 'tooManyAttempts' };

export interface PairingStatus {
  active: boolean;
  kind: PairKind | null;
  code: string | null;
  expiresInSecs: number;
  attemptsLeft: number;
  expired: boolean;
  result: PairingResult | null;
}

export interface WifiStatus {
  enabled: boolean;
  running: boolean;
  port: number | null;
  fingerprint: string | null;
  checkCode: string | null;
  browserPanel: boolean;
  hosts: string[];
  allowedHosts: string[];
  error: string | null;
}

export interface WifiUpdate {
  enabled?: boolean;
  browserPanel?: boolean;
  allowedHosts?: string[];
}

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

function str(v: unknown): string | null {
  return typeof v === 'string' ? v : null;
}

function num(v: unknown): number | null {
  return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
}

function pairKind(v: unknown): PairKind | null {
  return v === 'android' || v === 'browser' ? v : null;
}

export function parseDevice(raw: unknown): PairedDevice | null {
  if (!isRecord(raw)) return null;
  const id = str(raw.id);
  const name = str(raw.name);
  if (id === null || id === '' || name === null) return null;
  const info: PairedDevice['info'] = {};
  if (isRecord(raw.info)) {
    for (const key of ['model', 'os', 'app', 'locale'] as const) {
      const value = str(raw.info[key]);
      if (value !== null && value !== '') info[key] = value;
    }
  }
  return {
    id,
    name,
    kind: raw.kind === 'android' || raw.kind === 'browser' ? raw.kind : 'other',
    created: num(raw.created) ?? 0,
    lastSeen: num(raw.lastSeen),
    blocked: raw.blocked === true,
    layoutProfile: str(raw.layoutProfile),
    online: raw.online === true,
    info
  };
}

/** Reads the device array of `GET /api/devices` and of the `devices.paired` topic. Null when it is not an array. */
export function parseDevices(raw: unknown): PairedDevice[] | null {
  if (!Array.isArray(raw)) return null;
  const out: PairedDevice[] = [];
  for (const item of raw) {
    const device = parseDevice(item);
    if (device) out.push(device);
  }
  return out;
}

export function parsePairingStart(raw: unknown): PairingStart | null {
  if (!isRecord(raw)) return null;
  const kind = pairKind(raw.kind);
  const code = str(raw.code);
  const expiresAt = num(raw.expiresAt);
  const checkCode = str(raw.checkCode);
  if (kind === null || code === null || expiresAt === null || checkCode === null) return null;
  const qr = str(raw.qr) ?? '';
  return {
    kind,
    code,
    expiresAt,
    expiresInSecs: num(raw.expiresInSecs) ?? Math.max(1, Math.round((expiresAt - Date.now()) / 1000)),
    attempts: num(raw.attempts) ?? 0,
    checkCode,
    fingerprint: str(raw.fingerprint) ?? '',
    port: num(raw.port) ?? 0,
    hosts: strings(raw.hosts),
    name: str(raw.name) ?? '',
    qr,
    link: str(raw.link) ?? qr,
    url: str(raw.url)
  };
}

function parseResult(raw: unknown): PairingResult | null {
  if (!isRecord(raw)) return null;
  switch (raw.state) {
    case 'claimed':
      return { state: 'claimed', deviceId: str(raw.deviceId) ?? '', name: str(raw.name) ?? '' };
    case 'cancelled':
      return { state: 'cancelled' };
    case 'tooManyAttempts':
      return { state: 'tooManyAttempts' };
    default:
      return null;
  }
}

export function parsePairingStatus(raw: unknown): PairingStatus | null {
  if (!isRecord(raw) || typeof raw.active !== 'boolean') return null;
  return {
    active: raw.active,
    kind: pairKind(raw.kind),
    code: str(raw.code),
    expiresInSecs: num(raw.expiresInSecs) ?? 0,
    attemptsLeft: num(raw.attemptsLeft) ?? 0,
    expired: raw.expired === true,
    result: parseResult(raw.result)
  };
}

export function parseWifi(raw: unknown): WifiStatus | null {
  if (!isRecord(raw) || typeof raw.enabled !== 'boolean') return null;
  return {
    enabled: raw.enabled,
    running: raw.running === true,
    port: num(raw.port),
    fingerprint: str(raw.fingerprint),
    checkCode: str(raw.checkCode),
    browserPanel: raw.browserPanel === true,
    hosts: strings(raw.hosts),
    allowedHosts: strings(raw.allowedHosts),
    error: str(raw.error)
  };
}

// ---- Pairing dialog phases ----

export type Phase = 'waiting' | 'claimed' | 'expired' | 'tooManyAttempts' | 'cancelled';

/**
 * What the dialog shows for a status reply. A result wins over everything. Without a result, an expired or
 * finished pairing counts as expired, and so does a countdown that reached zero.
 */
export function phaseOf(status: PairingStatus, expiresAt: number, now: number): Phase {
  if (status.result) {
    return status.result.state === 'claimed'
      ? 'claimed'
      : status.result.state === 'cancelled'
        ? 'cancelled'
        : 'tooManyAttempts';
  }
  if (status.expired || !status.active || now >= expiresAt) return 'expired';
  return 'waiting';
}

export function remainingMs(expiresAt: number, now: number): number {
  return Math.max(0, expiresAt - now);
}

/** `m:ss`, rounded up so the display shows 0:01 until the code is really gone. */
export function formatCountdown(ms: number): string {
  const total = Math.ceil(Math.max(0, ms) / 1000);
  const m = Math.floor(total / 60);
  const s = total % 60;
  return `${m}:${s < 10 ? '0' : ''}${s}`;
}

/** Share of the code lifetime still left, 0 to 1. */
export function fractionLeft(expiresAt: number, now: number, totalMs: number): number {
  if (totalMs <= 0) return 0;
  return Math.min(1, remainingMs(expiresAt, now) / totalMs);
}

// ---- Display helpers ----

export interface Relative {
  key: MessageKey;
  n: number;
}

/** A coarse age for the device list. Null when the device never connected. */
export function relativeTime(ts: number | null, now: number): Relative | null {
  if (ts === null) return null;
  const secs = Math.floor((now - ts) / 1000);
  if (secs < 45) return { key: 'time.now', n: 0 };
  const mins = Math.round(secs / 60);
  if (mins < 60) return { key: 'time.minutes', n: Math.max(1, mins) };
  const hours = Math.round(secs / 3600);
  if (hours < 24) return { key: 'time.hours', n: hours };
  return { key: 'time.days', n: Math.round(secs / 86400) };
}

export const NAME_MAX = 40;

/** A device name as the agent accepts it: 1 to 40 characters after trimming. Null when invalid. */
export function cleanName(input: string): string | null {
  const name = input.trim();
  const length = [...name].length;
  return length >= 1 && length <= NAME_MAX ? name : null;
}

const PROFILE_PATTERN = /^[a-z0-9_-]{1,64}$/;

export function isValidProfile(input: string): boolean {
  return PROFILE_PATTERN.test(input);
}

const HOST_PATTERN = /^[a-z0-9]([a-z0-9.-]{0,251}[a-z0-9])?$/;

/** A host name or IPv4 address for the allowed list, lower-cased. Null when it is not one. */
export function cleanHost(input: string): string | null {
  const host = input.trim().toLowerCase();
  return HOST_PATTERN.test(host) ? host : null;
}

/** `192.168.1.5:47601, pc.local:47601` for the status line. */
export function listenAddresses(hosts: readonly string[], port: number | null): string {
  return hosts.map((h) => (port === null ? h : `${h}:${port}`)).join(', ');
}

/** The distinct layout profile names already used by devices, sorted. */
export function knownProfiles(devices: readonly PairedDevice[]): string[] {
  const set = new Set<string>();
  for (const d of devices) if (d.layoutProfile !== null) set.add(d.layoutProfile);
  return [...set].sort();
}

/** Replaces the device with the same id, or appends it. */
export function upsertDevice(list: readonly PairedDevice[], device: PairedDevice): PairedDevice[] {
  const index = list.findIndex((d) => d.id === device.id);
  if (index === -1) return [...list, device];
  return list.map((d, i) => (i === index ? device : d));
}
