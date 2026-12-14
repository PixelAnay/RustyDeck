// Capability reporting (BLUEPRINT.md 7.7, M6.8): what this computer can do, with a reason when it cannot.
// The agent publishes the `caps` topic: `{ caps: [available names], details: { name: { available, reason } } }`
// (docs/topics-m6.md). `details` lists every optional capability with a plain-language reason when it is missing.
import { t, type MessageKey } from './i18n';
import type { Shortcut, StepKind } from './shortcuts';

export interface Capability {
  id: string;
  available: boolean;
  /** Plain-language reason from the agent when `available` is false. */
  reason: string | null;
}

export const CAPS_TOPIC = 'caps';

function isRecord(v: unknown): v is Record<string, unknown> {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

/** Merges the available names and the details into one list, missing capabilities first. */
export function parseCaps(data: unknown): Capability[] | null {
  if (!isRecord(data)) return null;
  const names = Array.isArray(data.caps) ? data.caps.filter((c): c is string => typeof c === 'string') : [];
  const details = isRecord(data.details) ? data.details : {};
  const byId = new Map<string, Capability>();
  for (const id of names) byId.set(id, { id, available: true, reason: null });
  for (const [id, raw] of Object.entries(details)) {
    if (!isRecord(raw)) continue;
    const available = raw.available === true || (byId.has(id) && raw.available !== false);
    byId.set(id, { id, available, reason: !available && typeof raw.reason === 'string' && raw.reason.trim() !== '' ? raw.reason : null });
  }
  return [...byId.values()].sort((a, b) => Number(a.available) - Number(b.available) || a.id.localeCompare(b.id));
}

export interface Badge {
  tone: 'ok' | 'muted';
  label: MessageKey;
}

export function badgeFor(c: Pick<Capability, 'available'>): Badge {
  return c.available ? { tone: 'ok', label: 'cap.state.available' } : { tone: 'muted', label: 'cap.state.unavailable' };
}

/** What each capability is for, in words a user knows. */
export const CAP_NAME: Record<string, MessageKey> = {
  'media.control': 'cap.media.control',
  'audio.master': 'cap.audio.master',
  'audio.perApp': 'cap.audio.perApp',
  'audio.devices': 'cap.audio.devices',
  'audio.mic': 'cap.audio.mic',
  'input.keys': 'cap.input.keys',
  'input.text': 'cap.input.text',
  'launch.program': 'cap.launch.program',
  'sys.procs': 'cap.sys.procs',
  'sys.gpu.nvidia': 'cap.sys.gpu',
  'sys.privacy': 'cap.sys.privacy',
  'sys.apps': 'cap.sys.apps',
  'sys.power': 'cap.sys.power'
};

/** The readable name of a capability. An id the editor does not know is shown as it is. */
export function capName(id: string): string {
  const key = CAP_NAME[id];
  return key ? t(key) : id;
}

/** Why a capability is in this state. The agent's own words come first, because they name the actual cause. */
export function explainText(c: Capability): string {
  if (c.available) return t('cap.explain.available');
  return c.reason ?? t('cap.explain.unavailable');
}

/** Widgets and the capabilities they cannot work without. Used to tell the user which widgets will stay empty. */
export const WIDGET_NEEDS: Record<string, readonly string[]> = {
  'audio-mixer': ['audio.perApp'],
  volume: ['audio.master'],
  microphone: ['audio.mic'],
  'on-air': ['sys.privacy'],
  processes: ['sys.procs'],
  gpu: ['sys.gpu.nvidia'],
  'pc-apps': ['sys.apps'],
  power: ['sys.power'],
  'now-playing': ['media.control']
};

/** Widget types that a missing capability affects. A capability the agent does not mention is not counted. */
export function widgetsAffected(caps: readonly Capability[]): { type: string; capability: string; reason: string | null }[] {
  const byId = new Map(caps.map((c) => [c.id, c]));
  const out: { type: string; capability: string; reason: string | null }[] = [];
  for (const [type, needs] of Object.entries(WIDGET_NEEDS)) {
    for (const id of needs) {
      const cap = byId.get(id);
      if (cap && !cap.available) out.push({ type, capability: id, reason: cap.reason });
    }
  }
  return out;
}

const STEP_NEEDS: Partial<Record<StepKind, string>> = { keys: 'input.keys', text: 'input.text', launch: 'launch.program' };

/** The capabilities a shortcut relies on, in the order its steps use them, without repeats. */
export function shortcutNeeds(sc: Pick<Shortcut, 'kind' | 'steps' | 'on' | 'off'>): string[] {
  const own: Partial<Record<Shortcut['kind'], string>> = { keys: 'input.keys', text: 'input.text', launch: 'launch.program' };
  const direct = own[sc.kind];
  if (direct) return [direct];
  const out: string[] = [];
  for (const step of [...sc.steps, ...sc.on, ...sc.off]) {
    const need = STEP_NEEDS[step.kind];
    if (need && !out.includes(need)) out.push(need);
  }
  return out;
}