// Plugin review and approval (BLUEPRINT.md 16.3). A plugin is installed disabled. The user reads a plain-language
// review, then enabling records the content hash. A changed hash disables it until approved again.
// Shapes follow crates/rustydeck-agent/src/plugins_api.rs and crates/rd-plugins/src/store.rs (`Review`).
import type { MessageKey } from './i18n';

export type PluginState = 'disabled' | 'enabled' | 'changed';
export type ProviderKind = 'declarative' | 'command' | 'process';

export interface PluginAction {
  id: string;
  label: string;
  /** safe, confirm or dangerous (what the plugin's manifest declares). */
  risk: string;
}

export interface Plugin {
  id: string;
  name: string;
  version: string;
  author: string;
  license: string;
  description: string;
  /** Null for a plugin that only adds widgets. */
  kind: ProviderKind | null;
  /** A command or process provider runs code on this computer with the user's rights. */
  runsCode: boolean;
  /** The agent's own plain-language warnings, shown as written. */
  warnings: string[];
  /** Hosts it contacts, as host:port. */
  hosts: string[];
  /** Core topics its widgets may read. */
  reads: string[];
  topics: string[];
  actions: PluginAction[];
  /** Setting keys that hold secrets. Their values stay on the computer. */
  secrets: string[];
  widgets: string[];
  /** Hash of the files as installed. Enabling approves exactly this hash. */
  hash: string;
  enabled: boolean;
  /** True when the user approved exactly this hash. */
  approved: boolean;
  /** Why the agent switched it off by itself, for example because its files changed. */
  disabledReason: string | null;
  /** True when the plugin's code is running right now. */
  running: boolean;
}

export interface PluginList {
  plugins: Plugin[];
}

/** What an update asks for beyond the approved version (the agent's `PermissionDiff`). */
export interface PermissionDiff {
  addedHosts: string[];
  addedReads: string[];
  addedActions: string[];
  nowRunsCode: boolean;
}

export interface InstallOutcome {
  id: string;
  /** True when this replaced an installed version. */
  updated: boolean;
  diff: PermissionDiff;
}

/** Off, on, or switched off by the agent because the files no longer match what was approved. */
export function stateOf(p: Pick<Plugin, 'enabled' | 'disabledReason'>): PluginState {
  if (p.enabled) return 'enabled';
  return p.disabledReason !== null ? 'changed' : 'disabled';
}

export interface ReviewLine {
  text: MessageKey;
  params?: Record<string, string | number>;
  tone: 'info' | 'warn';
}

/** The review screen's lines, most serious first. Plain words, no jargon. */
export function reviewLines(p: Plugin): ReviewLine[] {
  const lines: ReviewLine[] = [];
  if (p.runsCode) lines.push({ text: 'pl.rev.runsCode', tone: 'warn' });
  else lines.push({ text: 'pl.rev.noCode', tone: 'info' });
  for (const host of p.hosts) lines.push({ text: 'pl.rev.network', params: { host }, tone: 'warn' });
  if (p.hosts.length === 0) lines.push({ text: 'pl.rev.noNetwork', tone: 'info' });
  for (const topic of p.reads) lines.push({ text: 'pl.rev.reads', params: { topic }, tone: 'info' });
  for (const a of p.actions) {
    lines.push({ text: a.risk === 'safe' ? 'pl.rev.action' : 'pl.rev.actionRisky', params: { id: a.id, risk: a.risk }, tone: a.risk === 'safe' ? 'info' : 'warn' });
  }
  for (const key of p.secrets) lines.push({ text: 'pl.rev.secret', params: { key }, tone: 'info' });
  return lines;
}

export function hasNewPermissions(d: PermissionDiff): boolean {
  return d.addedHosts.length + d.addedReads.length + d.addedActions.length > 0 || d.nowRunsCode;
}

/** Enabling a plugin that runs code needs a separate, explicit tick. */
export function canApprove(p: Pick<Plugin, 'enabled' | 'runsCode'>, acknowledged: boolean): boolean {
  return !p.enabled && (!p.runsCode || acknowledged);
}

function strings(v: unknown): string[] {
  return Array.isArray(v) ? v.filter((x): x is string => typeof x === 'string') : [];
}

const KINDS = new Set<string>(['declarative', 'command', 'process']);

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

/** One `Review` object from the agent. Null when it has no id or hash, which the editor cannot approve safely. */
export function parseReview(raw: unknown, running: readonly string[] = []): Plugin | null {
  if (!isRecord(raw) || typeof raw.id !== 'string' || typeof raw.hash !== 'string' || raw.hash === '') return null;
  const kind = typeof raw.kind === 'string' && KINDS.has(raw.kind) ? (raw.kind as ProviderKind) : null;
  const actions: PluginAction[] = [];
  for (const a of Array.isArray(raw.actions) ? raw.actions : []) {
    if (!isRecord(a) || typeof a.id !== 'string') continue;
    actions.push({ id: a.id, label: typeof a.label === 'string' ? a.label : a.id, risk: typeof a.risk === 'string' ? a.risk : 'confirm' });
  }
  return {
    id: raw.id,
    name: typeof raw.name === 'string' && raw.name !== '' ? raw.name : raw.id,
    version: typeof raw.version === 'string' ? raw.version : '',
    author: typeof raw.author === 'string' ? raw.author : '',
    license: typeof raw.license === 'string' ? raw.license : '',
    description: typeof raw.description === 'string' ? raw.description : '',
    kind,
    // A command or process provider is code, whatever the flag says.
    runsCode: raw.runsCode === true || kind === 'command' || kind === 'process',
    warnings: strings(raw.warnings),
    hosts: strings(raw.hosts),
    reads: strings(raw.reads),
    topics: strings(raw.topics),
    actions,
    secrets: strings(raw.secrets),
    widgets: strings(raw.widgets),
    hash: raw.hash,
    enabled: raw.enabled === true,
    approved: raw.approved === true,
    disabledReason: typeof raw.disabledReason === 'string' && raw.disabledReason !== '' ? raw.disabledReason : null,
    running: running.includes(raw.id)
  };
}

/** `GET /api/plugins`: `{ plugins: Review[], running: string[] }`. */
export function parsePluginList(body: unknown): PluginList | null {
  if (!isRecord(body) || !Array.isArray(body.plugins)) return null;
  const running = strings(body.running);
  const plugins: Plugin[] = [];
  for (const raw of body.plugins) {
    const p = parseReview(raw, running);
    if (p) plugins.push(p);
  }
  return { plugins };
}

/** The answer to an install: the id, whether it replaced a version, and what the new version asks for. */
export function parseInstallOutcome(body: unknown): InstallOutcome | null {
  if (!isRecord(body) || typeof body.id !== 'string') return null;
  const d = isRecord(body.diff) ? body.diff : {};
  return {
    id: body.id,
    updated: body.updated === true,
    diff: { addedHosts: strings(d.addedHosts), addedReads: strings(d.addedReads), addedActions: strings(d.addedActions), nowRunsCode: d.nowRunsCode === true }
  };
}

/**
 * The agent's plugin errors carry a sentence in `error`. Status codes tell the cause apart:
 * 409 the files changed since the review, 422 not a valid plugin, 403 refused, 404 unknown.
 */
export const PLUGIN_ERROR_BY_STATUS: Record<number, MessageKey> = {
  404: 'pl.err.unknown',
  409: 'pl.err.changed',
  422: 'pl.err.invalid',
  403: 'pl.err.denied'
};
