// Rules (BLUEPRINT.md 17.3): "when this is true for a while, do that". The editor shows each rule as a sentence.
import { t, type MessageKey } from './i18n';

export type FieldKind = 'number' | 'text' | 'time' | 'compare';
export interface ConditionField {
  key: string;
  kind: FieldKind;
  label: MessageKey;
  min?: number;
  max?: number;
  default: string | number;
}
export interface ConditionSpec {
  type: string;
  label: MessageKey;
  /** Sentence fragment, filled with the field values. */
  phrase: MessageKey;
  fields: readonly ConditionField[];
}

const PCT = (def: number): ConditionField => ({ key: 'value', kind: 'number', label: 'rules.f.percent', min: 1, max: 100, default: def });

export const conditions: readonly ConditionSpec[] = [
  { type: 'cpu_above', label: 'rules.c.cpuAbove', phrase: 'rules.p.cpuAbove', fields: [PCT(90)] },
  { type: 'cpu_temp_above', label: 'rules.c.cpuTempAbove', phrase: 'rules.p.cpuTempAbove', fields: [{ key: 'value', kind: 'number', label: 'rules.f.degrees', min: 30, max: 120, default: 85 }] },
  { type: 'media_playing', label: 'rules.c.mediaPlaying', phrase: 'rules.p.mediaPlaying', fields: [] },
  { type: 'app_in_front', label: 'rules.c.appInFront', phrase: 'rules.p.appInFront', fields: [{ key: 'text', kind: 'text', label: 'rules.f.program', default: '' }] },
  { type: 'process_running', label: 'rules.c.processRunning', phrase: 'rules.p.processRunning', fields: [{ key: 'text', kind: 'text', label: 'rules.f.program', default: '' }] },
  { type: 'mic_in_use', label: 'rules.c.micInUse', phrase: 'rules.p.micInUse', fields: [] },
  { type: 'camera_in_use', label: 'rules.c.cameraInUse', phrase: 'rules.p.cameraInUse', fields: [] },
  { type: 'idle_for', label: 'rules.c.idleFor', phrase: 'rules.p.idleFor', fields: [{ key: 'value', kind: 'number', label: 'rules.f.minutes', min: 1, max: 1440, default: 10 }] },
  {
    type: 'time_between',
    label: 'rules.c.timeBetween',
    phrase: 'rules.p.timeBetween',
    fields: [
      { key: 'from', kind: 'time', label: 'rules.f.from', default: '22:00' },
      { key: 'to', kind: 'time', label: 'rules.f.to', default: '07:00' }
    ]
  },
  {
    type: 'push_compare',
    label: 'rules.c.pushCompare',
    phrase: 'rules.p.pushCompare',
    fields: [
      { key: 'text', kind: 'text', label: 'rules.f.key', default: '' },
      { key: 'op', kind: 'compare', label: 'rules.f.op', default: 'eq' },
      { key: 'compareTo', kind: 'text', label: 'rules.f.compareTo', default: '' }
    ]
  },
  { type: 'push_stale', label: 'rules.c.pushStale', phrase: 'rules.p.pushStale', fields: [{ key: 'text', kind: 'text', label: 'rules.f.key', default: '' }, { key: 'value', kind: 'number', label: 'rules.f.seconds', min: 1, max: 86400, default: 300 }] },
  { type: 'phone_battery_below', label: 'rules.c.batteryBelow', phrase: 'rules.p.batteryBelow', fields: [PCT(20)] },
  { type: 'phone_battery_above', label: 'rules.c.batteryAbove', phrase: 'rules.p.batteryAbove', fields: [PCT(90)] },
  { type: 'session_locked', label: 'rules.c.sessionLocked', phrase: 'rules.p.sessionLocked', fields: [] }
];

export const COMPARE_OPS: readonly { value: string; label: MessageKey }[] = [
  { value: 'eq', label: 'rules.op.eq' },
  { value: 'ne', label: 'rules.op.ne' },
  { value: 'gt', label: 'rules.op.gt' },
  { value: 'lt', label: 'rules.op.lt' }
];

export interface Condition {
  type: string;
  value?: number;
  text?: string;
  from?: string;
  to?: string;
  op?: string;
  compareTo?: string;
}

export type ActionType = 'goto_page' | 'notify' | 'set_push' | 'run_shortcut' | 'night_mode';
export interface RuleAction {
  type: ActionType;
  /** goto_page: page id. notify: message. set_push: key. run_shortcut: shortcut id. */
  text?: string;
  /** set_push: the value. */
  value?: string;
  /** goto_page: seconds to show a countdown first. night_mode: unused. */
  seconds?: number;
  on?: boolean;
}

export interface ActionSpec {
  type: ActionType;
  label: MessageKey;
}
export const actionSpecs: readonly ActionSpec[] = [
  { type: 'goto_page', label: 'rules.a.gotoPage' },
  { type: 'notify', label: 'rules.a.notify' },
  { type: 'set_push', label: 'rules.a.setPush' },
  { type: 'run_shortcut', label: 'rules.a.runShortcut' },
  { type: 'night_mode', label: 'rules.a.nightMode' }
];

export interface Rule {
  id: string;
  name: string;
  enabled: boolean;
  mode: 'all' | 'any';
  when: Condition[];
  /** The condition has to hold this many seconds before the rule fires. */
  forSecs: number;
  then: RuleAction[];
  cooldownSecs: number;
  /** Undo the actions when the condition ends (night mode, page switch). */
  whileActive: boolean;
}

export interface RulesFile {
  /** Top-level keys other than "rules" (such as paused_until), written back unchanged. */

  rest: Record<string, unknown>;
  rules: Rule[];
}

export const MAX_CONDITIONS = 20;
export const MAX_ACTIONS = 10;

export function specOf(type: string): ConditionSpec | undefined {
  return conditions.find((c) => c.type === type);
}

type Bag = Record<string, string | number | undefined>;

export function fieldValue(c: Condition, key: string): string | number {
  return (c as unknown as Bag)[key] ?? '';
}

export function writeField(c: Condition, key: string, raw: string, numeric: boolean): void {
  (c as unknown as Bag)[key] = numeric ? Number(raw) : raw;
}

export function newCondition(type: string): Condition {
  const c: Condition = { type };
  for (const f of specOf(type)?.fields ?? []) {
    (c as unknown as Bag)[f.key] = f.default;
  }
  return c;
}

export function newAction(type: ActionType): RuleAction {
  if (type === 'night_mode') return { type, on: true };
  if (type === 'goto_page') return { type, text: '', seconds: 0 };
  if (type === 'set_push') return { type, text: '', value: '' };
  return { type, text: '' };
}

export function newRule(existing: readonly Rule[]): Rule {
  const taken = new Set(existing.map((r) => r.id));
  let n = existing.length + 1;
  while (taken.has(`rule_${n}`)) n += 1;
  return { id: `rule_${n}`, name: '', enabled: true, mode: 'all', when: [newCondition('cpu_above')], forSecs: 0, then: [newAction('notify')], cooldownSecs: 60, whileActive: false };
}

export function conditionPhrase(c: Condition): string {
  const spec = specOf(c.type);
  if (!spec) return c.type;
  const opLabel = COMPARE_OPS.find((o) => o.value === c.op);
  return t(spec.phrase, {
    value: c.value ?? '',
    text: c.text ?? '',
    from: c.from ?? '',
    to: c.to ?? '',
    op: opLabel ? t(opLabel.label) : '',
    compareTo: c.compareTo ?? ''
  });
}

export function actionPhrase(a: RuleAction, pageTitle: (id: string) => string = (id) => id, shortcutLabel: (id: string) => string = (id) => id): string {
  switch (a.type) {
    case 'goto_page':
      return (a.seconds ?? 0) > 0
        ? t('rules.pa.gotoPageIn', { page: pageTitle(a.text ?? ''), seconds: a.seconds ?? 0 })
        : t('rules.pa.gotoPage', { page: pageTitle(a.text ?? '') });
    case 'notify':
      return t('rules.pa.notify', { text: a.text ?? '' });
    case 'set_push':
      return t('rules.pa.setPush', { key: a.text ?? '', value: a.value ?? '' });
    case 'run_shortcut':
      return t('rules.pa.runShortcut', { name: shortcutLabel(a.text ?? '') });
    case 'night_mode':
      return a.on === false ? t('rules.pa.nightOff') : t('rules.pa.nightOn');
  }
}

/** "When CPU is above 90 % for 15 s, show page System." Empty when the rule has nothing to say yet. */
export function sentence(rule: Rule, pageTitle?: (id: string) => string, shortcutLabel?: (id: string) => string): string {
  if (rule.when.length === 0 || rule.then.length === 0) return '';
  const joiner = t(rule.mode === 'all' ? 'rules.joinAll' : 'rules.joinAny');
  const when = rule.when.map(conditionPhrase).join(joiner);
  const forPart = rule.forSecs > 0 ? t('rules.forSecs', { seconds: rule.forSecs }) : '';
  const then = rule.then.map((a) => actionPhrase(a, pageTitle, shortcutLabel)).join(t('rules.joinThen'));
  return t('rules.sentence', { when, for: forPart, then });
}

export interface RuleProblem {
  field: 'when' | 'then' | 'for' | 'cooldown';
  message: MessageKey;
}

const TIME = /^([01]\d|2[0-3]):[0-5]\d$/;
/** Push keys are lower case: a to z, 0 to 9, dot, dash, underscore, up to 64 (the agent's rule). */
export const PUSH_KEY = /^[a-z0-9._-]{1,64}$/;

export function validateRule(rule: Rule): RuleProblem[] {
  const out: RuleProblem[] = [];
  if (rule.when.length === 0) out.push({ field: 'when', message: 'rules.err.noWhen' });
  if (rule.when.length > MAX_CONDITIONS) out.push({ field: 'when', message: 'rules.err.tooMany' });
  for (const c of rule.when) {
    const spec = specOf(c.type);
    if (!spec) continue;
    for (const f of spec.fields) {
      const v = (c as unknown as Bag)[f.key];
      if (f.kind === 'number' && !(typeof v === 'number' && Number.isFinite(v) && v >= (f.min ?? -Infinity) && v <= (f.max ?? Infinity))) {
        out.push({ field: 'when', message: 'rules.err.number' });
      } else if (f.kind === 'time' && !(typeof v === 'string' && TIME.test(v))) {
        out.push({ field: 'when', message: 'rules.err.time' });
      } else if (f.kind === 'text' && !(typeof v === 'string' && v.trim() !== '')) {
        out.push({ field: 'when', message: 'rules.err.text' });
      } else if (f.key === 'text' && (c.type === 'push_compare' || c.type === 'push_stale') && !PUSH_KEY.test(String(v))) {
        out.push({ field: 'when', message: 'rules.err.pushKey' });
      }
    }
  }
  if (rule.then.length === 0) out.push({ field: 'then', message: 'rules.err.noThen' });
  if (rule.then.length > MAX_ACTIONS) out.push({ field: 'then', message: 'rules.err.tooManyActions' });
  for (const a of rule.then) {
    if (a.type !== 'night_mode' && (a.text ?? '').trim() === '') out.push({ field: 'then', message: 'rules.err.actionTarget' });
    else if (a.type === 'set_push' && !PUSH_KEY.test(a.text ?? '')) out.push({ field: 'then', message: 'rules.err.pushKey' });
  }
  if (!(rule.forSecs >= 0 && rule.forSecs <= 3600)) out.push({ field: 'for', message: 'rules.err.for' });
  if (!(rule.cooldownSecs >= 0 && rule.cooldownSecs <= 86400)) out.push({ field: 'cooldown', message: 'rules.err.cooldown' });
  return dedupe(out);
}

function dedupe(list: RuleProblem[]): RuleProblem[] {
  const seen = new Set<string>();
  return list.filter((p) => {
    const k = p.field + p.message;
    if (seen.has(k)) return false;
    seen.add(k);
    return true;
  });
}

export interface RuleExample {
  id: string;
  title: MessageKey;
  rule: Omit<Rule, 'id'>;
}

const base = { enabled: true, mode: 'all' as const, cooldownSecs: 60, whileActive: false };

export const examples: readonly RuleExample[] = [
  {
    id: 'cpu-high',
    title: 'rules.ex.cpuHigh',
    rule: { ...base, name: '', when: [{ type: 'cpu_above', value: 90 }], forSecs: 15, then: [{ type: 'goto_page', text: 'system', seconds: 0 }], whileActive: true }
  },
  {
    id: 'mic-live',
    title: 'rules.ex.micLive',
    rule: { ...base, name: '', when: [{ type: 'mic_in_use' }], forSecs: 0, then: [{ type: 'set_push', text: 'on_air', value: 'true' }], whileActive: true }
  },
  {
    id: 'idle-clock',
    title: 'rules.ex.idleClock',
    rule: { ...base, name: '', when: [{ type: 'idle_for', value: 10 }], forSecs: 0, then: [{ type: 'goto_page', text: 'clock', seconds: 0 }], whileActive: true }
  },
  {
    id: 'battery-low',
    title: 'rules.ex.batteryLow',
    rule: { ...base, name: '', when: [{ type: 'phone_battery_below', value: 20 }], forSecs: 0, then: [{ type: 'notify', text: 'Phone battery is low' }], cooldownSecs: 1800 }
  },
  {
    id: 'night',
    title: 'rules.ex.night',
    rule: { ...base, name: '', when: [{ type: 'time_between', from: '22:00', to: '07:00' }], forSecs: 0, then: [{ type: 'night_mode', on: true }], whileActive: true }
  }
];

export function ruleFromExample(example: RuleExample, existing: readonly Rule[]): Rule {
  const fresh = newRule(existing);
  return { ...structuredClone(example.rule), id: fresh.id };
}

const ACTIONS = new Set<string>(actionSpecs.map((a) => a.type));

function num(v: unknown, fallback: number): number {
  return typeof v === 'number' && Number.isFinite(v) ? v : fallback;
}

/** Reads the `rules` config section. Unknown condition types are kept, so a plugin's rule survives an edit. */
export function parseRules(data: unknown): RulesFile {
  const record = typeof data === 'object' && data !== null ? (data as Record<string, unknown>) : {};
  const list = Array.isArray(record.rules) ? record.rules : [];
  const rules: Rule[] = [];
  for (const raw of list) {
    if (typeof raw !== 'object' || raw === null) continue;
    const r = raw as Record<string, unknown>;
    if (typeof r.id !== 'string') continue;
    const when = Array.isArray(r.when) ? r.when.filter((c): c is Condition => typeof c === 'object' && c !== null && typeof (c as Condition).type === 'string') : [];
    const then = Array.isArray(r.then)
      ? r.then.filter((a): a is RuleAction => typeof a === 'object' && a !== null && ACTIONS.has(String((a as RuleAction).type)))
      : [];
    rules.push({
      id: r.id,
      name: typeof r.name === 'string' ? r.name : '',
      enabled: r.enabled !== false,
      mode: r.mode === 'any' ? 'any' : 'all',
      when,
      forSecs: num(r.forSecs, 0),
      then,
      cooldownSecs: num(r.cooldownSecs, 0),
      whileActive: r.whileActive === true
    });
  }
  const { rules: _rules, ...rest } = record;
  return { rest, rules };
}

export interface RuleTestResult {
  /** True when the rule would fire if its conditions held now. */
  wouldFire: boolean;
  /** One entry per condition: met now, or null when the value is not known. */
  conditions: (boolean | null)[];
}

export function parseRuleTest(body: unknown): RuleTestResult | null {
  if (typeof body !== 'object' || body === null) return null;
  const r = body as Record<string, unknown>;
  if (typeof r.wouldFire !== 'boolean' || !Array.isArray(r.conditions)) return null;
  return { wouldFire: r.wouldFire, conditions: r.conditions.map((c) => (typeof c === 'boolean' ? c : null)) };
}

export function serializeRules(file: RulesFile): Record<string, unknown> {
  return { ...file.rest, rules: file.rules };
}

/** What the agent publishes on the `rules.state` topic. */
export interface RuleStatus {
  id: string;
  active: boolean;
  /** The condition holds but the "for" time has not passed yet. */
  pending: boolean;
  lastFiredMs: number | null;
}

export interface RulesState {
  paused: boolean;
  /** Unix milliseconds, or null when not paused. */
  pausedUntil: number | null;
  statuses: RuleStatus[];
  /** Plain messages about rules the agent could not load. */
  errors: string[];
}

/** The agent sends `{ ruleId: message }`. Older shapes sent a list of messages. Each becomes one plain line. */
function ruleErrors(raw: unknown): string[] {
  if (Array.isArray(raw)) return raw.map((e) => (typeof e === 'string' ? e : JSON.stringify(e)));
  if (typeof raw === 'object' && raw !== null) return Object.entries(raw).map(([id, msg]) => `${id}: ${typeof msg === 'string' ? msg : JSON.stringify(msg)}`);
  return [];
}

export function parseRulesState(data: unknown): RulesState | null {
  if (typeof data !== 'object' || data === null) return null;
  const r = data as Record<string, unknown>;
  const statuses: RuleStatus[] = [];
  for (const raw of Array.isArray(r.rules) ? r.rules : []) {
    const s = raw as Record<string, unknown> | null;
    if (!s || typeof s.id !== 'string') continue;
    statuses.push({ id: s.id, active: s.active === true, pending: s.pending === true, lastFiredMs: typeof s.lastFiredMs === 'number' ? s.lastFiredMs : null });
  }
  return {
    paused: r.paused === true,
    pausedUntil: typeof r.pausedUntil === 'number' ? r.pausedUntil : null,
    statuses,
    errors: ruleErrors(r.errors)
  };
}

export function isPaused(state: Pick<RulesState, 'pausedUntil'>, now: number): boolean {
  return state.pausedUntil !== null && state.pausedUntil > now;
}

/** Minutes left, rounded up, for "Paused, 42 min left". */
export function pauseMinutesLeft(state: Pick<RulesState, 'pausedUntil'>, now: number): number {
  return state.pausedUntil === null ? 0 : Math.max(0, Math.ceil((state.pausedUntil - now) / 60_000));
}
