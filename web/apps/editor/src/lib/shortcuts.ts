// Shortcuts (BLUEPRINT.md 7.5): things the PC does when a button is pressed. The phone sends the action id only,
// the PC holds what it does. This file is the editor's model, validation and plain-language summary, plus the mapping
// to and from the agent's `actions` config section (`{ actions: [{ id, label, risk, kind, options }] }`, see
// crates/rustydeck-agent/src/platform/shortcuts.rs and macros.rs).
import { t, type MessageKey } from './i18n';

export type ShortcutKind = 'launch' | 'keys' | 'text' | 'macro' | 'cycle' | 'toggle' | 'number';
export const SHORTCUT_KINDS: readonly ShortcutKind[] = ['launch', 'keys', 'text', 'macro', 'cycle', 'toggle', 'number'];
export const KIND_LABEL: Record<ShortcutKind, MessageKey> = {
  launch: 'sc.kind.launch',
  keys: 'sc.kind.keys',
  text: 'sc.kind.text',
  macro: 'sc.kind.macro',
  cycle: 'sc.kind.cycle',
  toggle: 'sc.kind.toggle',
  number: 'sc.kind.number'
};
export const KIND_HELP: Record<ShortcutKind, MessageKey> = {
  launch: 'sc.kind.launch.help',
  keys: 'sc.kind.keys.help',
  text: 'sc.kind.text.help',
  macro: 'sc.kind.macro.help',
  cycle: 'sc.kind.cycle.help',
  toggle: 'sc.kind.toggle.help',
  number: 'sc.kind.number.help'
};

export type StepKind = 'keys' | 'text' | 'wait' | 'launch';
export const STEP_KINDS: readonly StepKind[] = ['keys', 'text', 'wait', 'launch'];
export const STEP_LABEL: Record<StepKind, MessageKey> = {
  keys: 'sc.step.keys',
  text: 'sc.step.text',
  wait: 'sc.step.wait',
  launch: 'sc.step.launch'
};

export interface Step {
  kind: StepKind;
  /** Chord, text, milliseconds or program path, depending on the kind. */
  value: string;
}

export interface NumberInput {
  min: number;
  max: number;
  step: number;
}

export type Risk = 'safe' | 'confirm' | 'dangerous';

export interface Shortcut {
  id: string;
  label: string;
  kind: ShortcutKind;
  risk: Risk;
  /** launch: full path of the program. keys: chord such as Ctrl+Shift+M. text: what is typed. */
  value: string;
  /** launch: one argument per line. */
  args: string;
  cwd: string;
  /** macro, cycle (one step per entry) and number (what runs with the typed number). */
  steps: Step[];
  /** toggle: what runs when it switches on and off. */
  on: Step[];
  off: Step[];
  initial: boolean;
  number: NumberInput;
  /** Fields the editor does not edit (enabled, max_per_sec, ...), written back unchanged. */
  extra: Record<string, unknown>;
}

export interface ActionsFile {
  /** Top-level keys other than `actions`, written back unchanged. */
  rest: Record<string, unknown>;
  /** Entries the editor cannot edit (built-in kinds, grouped steps). Kept as they are. */
  foreign: { id: string; raw: unknown }[];
  shortcuts: Shortcut[];
}

export const MAX_STEPS = 16;
export const MAX_CYCLE = 32;
export const MAX_DELAY_MS = 3000;
export const MAX_LABEL = 40;
export const MAX_TEXT = 500;
export const MAX_ARGS = 32;

const MODIFIERS = ['ctrl', 'control', 'alt', 'shift', 'win', 'meta', 'cmd', 'super'];
const NAMED_KEYS = [
  'enter', 'tab', 'space', 'esc', 'escape', 'backspace', 'delete', 'insert', 'home', 'end', 'pageup', 'pagedown',
  'up', 'down', 'left', 'right', 'printscreen', 'mute', 'volumeup', 'volumedown', 'playpause', 'next', 'previous', 'stop'
];

/** "Ctrl+Shift+M": zero or more modifiers and exactly one key, which is a letter, digit, F1 to F24 or a named key. */
export function isValidChord(chord: string): boolean {
  const parts = chord.split('+').map((p) => p.trim().toLowerCase());
  if (parts.length === 0 || parts.some((p) => p === '')) return false;
  const key = parts[parts.length - 1] ?? '';
  const mods = parts.slice(0, -1);
  if (mods.some((m) => !MODIFIERS.includes(m)) || new Set(mods).size !== mods.length) return false;
  if (MODIFIERS.includes(key)) return false;
  return /^[a-z0-9]$/.test(key) || /^f([1-9]|1[0-9]|2[0-4])$/.test(key) || NAMED_KEYS.includes(key);
}

/** A full path: a drive letter, a UNC share or a leading slash. The agent refuses relative paths. */
export function isFullPath(path: string): boolean {
  const p = path.trim();
  return /^[a-z]:[\\/]/i.test(p) || p.startsWith('\\\\') || p.startsWith('/');
}

export interface Problem {
  field: string;
  message: MessageKey;
}

export function newStep(kind: StepKind = 'keys'): Step {
  return { kind, value: '' };
}

export function newShortcut(kind: ShortcutKind, existing: readonly { id: string }[]): Shortcut {
  return {
    id: uniqueShortcutId('shortcut', existing),
    label: '',
    kind,
    risk: 'confirm',
    value: '',
    args: '',
    cwd: '',
    steps: kind === 'macro' || kind === 'cycle' || kind === 'number' ? [newStep()] : [],
    on: kind === 'toggle' ? [newStep()] : [],
    off: kind === 'toggle' ? [newStep()] : [],
    initial: false,
    number: { min: 0, max: 100, step: 1 },
    extra: {}
  };
}

/** Ids are letters, digits, dot, dash and underscore, up to 64 (agent rule). */
export function uniqueShortcutId(seed: string, existing: readonly { id: string }[]): string {
  const stem = ('sc_' + (seed.toLowerCase().replace(/[^a-z0-9]+/g, '_').replace(/^_+|_+$/g, '') || 'shortcut')).slice(0, 56);
  const taken = new Set(existing.map((s) => s.id));
  if (!taken.has(stem)) return stem;
  for (let n = 2; ; n += 1) if (!taken.has(`${stem}_${n}`)) return `${stem}_${n}`;
}

export function delayMs(steps: readonly Step[]): number {
  return steps.reduce((sum, s) => sum + (s.kind === 'wait' ? Math.max(0, Number(s.value) || 0) : 0), 0);
}

export function argList(args: string): string[] {
  return args.split(/\r?\n/).map((a) => a.trim()).filter((a) => a !== '');
}

function stepProblems(steps: readonly Step[], field: string, min: number, max: number): Problem[] {
  const out: Problem[] = [];
  if (steps.length < min) out.push({ field, message: min > 1 ? 'sc.err.cycleItems' : 'sc.err.noSteps' });
  if (steps.length > max) out.push({ field, message: 'sc.err.tooManySteps' });
  if (delayMs(steps) > MAX_DELAY_MS) out.push({ field, message: 'sc.err.tooLong' });
  for (const s of steps) {
    if (s.kind === 'keys' && !isValidChord(s.value)) out.push({ field, message: 'sc.err.chord' });
    else if (s.kind === 'wait' && !(Number.isInteger(Number(s.value)) && Number(s.value) >= 0 && s.value.trim() !== '')) out.push({ field, message: 'sc.err.wait' });
    else if (s.kind === 'text' && (s.value === '' || [...s.value].length > MAX_TEXT)) out.push({ field, message: 'sc.err.stepEmpty' });
    else if (s.kind === 'launch' && !isFullPath(s.value)) out.push({ field, message: 'sc.err.launch' });
  }
  return dedupe(out);
}

function dedupe(list: Problem[]): Problem[] {
  const seen = new Set<string>();
  return list.filter((p) => {
    const k = p.field + p.message;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

export function validateShortcut(sc: Shortcut): Problem[] {
  const out: Problem[] = [];
  const label = sc.label.trim();
  if (label === '') out.push({ field: 'label', message: 'sc.err.label' });
  else if ([...label].length > MAX_LABEL) out.push({ field: 'label', message: 'sc.err.labelLong' });
  switch (sc.kind) {
    case 'launch':
      if (!isFullPath(sc.value)) out.push({ field: 'value', message: 'sc.err.launch' });
      if (argList(sc.args).length > MAX_ARGS) out.push({ field: 'args', message: 'sc.err.args' });
      if (sc.cwd.trim() !== '' && !isFullPath(sc.cwd)) out.push({ field: 'cwd', message: 'sc.err.cwd' });
      break;
    case 'keys':
      if (!isValidChord(sc.value)) out.push({ field: 'value', message: 'sc.err.chord' });
      break;
    case 'text':
      if (sc.value === '' || [...sc.value].length > MAX_TEXT) out.push({ field: 'value', message: 'sc.err.text' });
      break;
    case 'macro':
      out.push(...stepProblems(sc.steps, 'steps', 1, MAX_STEPS));
      break;
    case 'cycle':
      out.push(...stepProblems(sc.steps, 'steps', 2, MAX_CYCLE));
      break;
    case 'toggle':
      out.push(...stepProblems(sc.on, 'on', 1, MAX_STEPS), ...stepProblems(sc.off, 'off', 1, MAX_STEPS));
      break;
    case 'number': {
      out.push(...stepProblems(sc.steps, 'steps', 1, MAX_STEPS));
      const { min, max, step } = sc.number;
      if (![min, max, step].every(Number.isFinite) || min >= max || step <= 0 || step > max - min) {
        out.push({ field: 'number', message: 'sc.err.number' });
      }
      break;
    }
  }
  return out;
}

/** One plain line for the list: what pressing the button does. */
export function describeShortcut(sc: Shortcut): string {
  switch (sc.kind) {
    case 'launch':
      return t('sc.sum.launch', { target: sc.value });
    case 'keys':
      return t('sc.sum.keys', { chord: sc.value });
    case 'text':
      return t('sc.sum.text', { count: [...sc.value].length });
    case 'macro':
      return t('sc.sum.macro', { count: sc.steps.length });
    case 'cycle':
      return t('sc.sum.cycle', { count: sc.steps.length });
    case 'toggle':
      return t('sc.sum.toggle');
    case 'number':
      return t('sc.sum.number', { min: sc.number.min, max: sc.number.max });
  }
}

// ---- Wire format ----

type Json = Record<string, unknown>;

function isRecord(v: unknown): v is Json {
  return typeof v === 'object' && v !== null && !Array.isArray(v);
}

function stepToWire(s: Step): Json {
  switch (s.kind) {
    case 'keys':
      return { keys: s.value.trim() };
    case 'text':
      return { text: s.value };
    case 'wait':
      return { delay_ms: Math.max(0, Math.round(Number(s.value) || 0)) };
    case 'launch':
      return { launch: { program: s.value.trim(), args: [] } };
  }
}

function stepFromWire(v: unknown): Step | null {
  if (!isRecord(v) || Object.keys(v).length !== 1) return null;
  if (typeof v.keys === 'string') return { kind: 'keys', value: v.keys };
  if (typeof v.text === 'string') return { kind: 'text', value: v.text };
  if (typeof v.delay_ms === 'number') return { kind: 'wait', value: String(v.delay_ms) };
  if (isRecord(v.launch) && typeof v.launch.program === 'string' && (v.launch.args === undefined || (Array.isArray(v.launch.args) && v.launch.args.length === 0)) && Object.keys(v.launch).every((k) => k === 'program' || k === 'args')) {
    return { kind: 'launch', value: v.launch.program };
  }
  return null;
}

/** A group is one step or a list of steps. Returns null when any step is something the editor cannot show. */
function groupFromWire(v: unknown): Step[] | null {
  const list = Array.isArray(v) ? v : [v];
  const steps: Step[] = [];
  for (const item of list) {
    const s = stepFromWire(item);
    if (!s) return null;
    steps.push(s);
  }
  return steps;
}

export function shortcutToWire(sc: Shortcut): Json {
  const entry: Json = { ...sc.extra, id: sc.id, label: sc.label.trim(), risk: sc.risk, kind: sc.kind };
  switch (sc.kind) {
    case 'launch': {
      const options: Json = { program: sc.value.trim(), args: argList(sc.args) };
      if (sc.cwd.trim() !== '') options.cwd = sc.cwd.trim();
      entry.options = options;
      break;
    }
    case 'keys':
      entry.options = { keys: sc.value.trim() };
      break;
    case 'text':
      entry.options = { text: sc.value };
      break;
    case 'macro':
    case 'cycle':
      entry.options = { steps: sc.steps.map(stepToWire) };
      break;
    case 'toggle':
      entry.options = { on: sc.on.map(stepToWire), off: sc.off.map(stepToWire), initial: sc.initial };
      break;
    case 'number':
      entry.options = { min: sc.number.min, max: sc.number.max, step: sc.number.step, steps: sc.steps.map(stepToWire) };
      break;
  }
  return entry;
}

const KINDS = new Set<string>(SHORTCUT_KINDS);
const RISKS = new Set<string>(['safe', 'confirm', 'dangerous']);
const KNOWN_ENTRY_KEYS = new Set(['id', 'label', 'risk', 'kind', 'options']);

/** One `actions` entry as a shortcut, or null when the editor cannot represent it faithfully. */
export function shortcutFromWire(raw: unknown): Shortcut | null {
  if (!isRecord(raw) || typeof raw.id !== 'string' || typeof raw.kind !== 'string' || !KINDS.has(raw.kind)) return null;
  const kind = raw.kind as ShortcutKind;
  const options = isRecord(raw.options) ? raw.options : {};
  const sc = newShortcut(kind, []);
  sc.id = raw.id;
  sc.label = typeof raw.label === 'string' ? raw.label : '';
  sc.risk = typeof raw.risk === 'string' && RISKS.has(raw.risk) ? (raw.risk as Risk) : 'confirm';
  sc.extra = Object.fromEntries(Object.entries(raw).filter(([k]) => !KNOWN_ENTRY_KEYS.has(k)));
  switch (kind) {
    case 'launch':
      if (typeof options.program !== 'string') return null;
      sc.value = options.program;
      if (options.args !== undefined) {
        if (!Array.isArray(options.args) || !options.args.every((a) => typeof a === 'string' && !a.includes('\n'))) return null;
        sc.args = (options.args as string[]).join('\n');
      }
      if (typeof options.cwd === 'string') sc.cwd = options.cwd;
      return sc;
    case 'keys':
      if (typeof options.keys !== 'string') return null;
      sc.value = options.keys;
      return sc;
    case 'text':
      if (typeof options.text !== 'string') return null;
      sc.value = options.text;
      return sc;
    case 'macro':
    case 'cycle': {
      const list = Array.isArray(options.steps) ? options.steps : null;
      if (!list) return null;
      const steps: Step[] = [];
      for (const item of list) {
        // A macro's steps are one group, a cycle's entries are one group each. Only single steps are editable.
        const group = groupFromWire(item);
        if (!group || group.length !== 1) return null;
        steps.push(group[0] as Step);
      }
      sc.steps = steps;
      return sc;
    }
    case 'toggle': {
      const on = groupFromWire(options.on);
      const off = groupFromWire(options.off);
      if (!on || !off) return null;
      sc.on = on;
      sc.off = off;
      sc.initial = options.initial === true;
      return sc;
    }
    case 'number': {
      const list = Array.isArray(options.steps) ? options.steps : null;
      if (!list) return null;
      const steps: Step[] = [];
      for (const item of list) {
        const s = stepFromWire(item);
        if (!s) return null;
        steps.push(s);
      }
      sc.steps = steps;
      sc.number = {
        min: typeof options.min === 'number' ? options.min : 0,
        max: typeof options.max === 'number' ? options.max : 100,
        step: typeof options.step === 'number' ? options.step : 1
      };
      return sc;
    }
  }
}

/** Reads the `actions` config section. Entries the editor cannot edit are kept aside and written back untouched. */
export function parseActions(data: unknown): ActionsFile {
  const record = isRecord(data) ? data : {};
  const { actions, ...rest } = record;
  const list = Array.isArray(actions) ? actions : [];
  const file: ActionsFile = { rest, foreign: [], shortcuts: [] };
  for (const raw of list) {
    const sc = shortcutFromWire(raw);
    if (sc) file.shortcuts.push(sc);
    else file.foreign.push({ id: isRecord(raw) && typeof raw.id === 'string' ? raw.id : '', raw });
  }
  return file;
}

export function serializeActions(file: ActionsFile): Json {
  return { ...file.rest, actions: [...file.foreign.map((f) => f.raw), ...file.shortcuts.map(shortcutToWire)] };
}

/** Test result: the action ran, or the code the agent (or the connection) gave for why it did not. */
export type TestResult = { ok: true } | { ok: false; code: string; message: string };

/** From the hub's answer to an `act` (hub.ts `ActResult`). */
export function toTestResult(result: { ok: true } | { ok: false; code: string; message: string }): TestResult {
  return result.ok ? { ok: true } : { ok: false, code: result.code, message: result.message };
}

export const TEST_ERROR_KEY: Record<string, MessageKey> = {
  unknown_action: 'sc.test.unknown',
  not_available: 'sc.test.notAvailable',
  not_allowed: 'sc.test.notAllowed',
  invalid_args: 'sc.test.invalidArgs',
  rate_limited: 'sc.test.rateLimited',
  hold_required: 'sc.test.hold',
  failed: 'sc.test.failed',
  timeout: 'sc.test.timeout',
  unreachable: 'sc.test.noRoute'
};
