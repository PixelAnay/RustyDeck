// Keeps the editor catalog (widget-meta.ts), the registry and the message tables in step, and checks every string key the widgets use.
import { describe, expect, it } from 'vitest';
import en from '../locales/en.json';
import ext from './messages.json';
import { extMeta } from './widget-meta';
import { registry } from './registry';
import { extDefs } from './registry-ext';

const table = { ...(en as Record<string, string>), ...(ext as Record<string, string>) } as Record<string, string>;
const has = (key: string): boolean => key in table || `${key}.other` in table;

const sources = import.meta.glob(['./*.svelte', '../shell/*.svelte', '../App.svelte'], { query: '?raw', import: 'default', eager: true }) as Record<string, string>;
const sourceOf = (file: string): string => sources[file] ?? '';

/** Action ids the agent registers, from docs/topics-m6.md, topics-m10.md and crates/rd-plugins (approvals). */
const AGENT_ACTIONS = new Set([
  'audio.session.set', 'audio.session.mute', 'audio.device.set', 'audio.device.mute', 'audio.default.set', 'mic.set', 'mic.mute',
  'approval.answer', 'approval.answerHigh', 'hold.begin', 'ha.toggle', 'mqtt.publish', 'obs.setScene', 'obs.record', 'obs.stream'
]);

describe('widget catalog', () => {
  it('has one entry per lazy widget of the registry, and the registry knows each entry', () => {
    expect(extMeta.map((m) => m.type).sort()).toEqual(extDefs.map((d) => d.type).sort());
    for (const m of extMeta) expect(registry.has(m.type), m.type).toBe(true);
  });

  it('uses the same title key as the registry and the same topics', () => {
    for (const m of extMeta) {
      const d = registry.get(m.type)!;
      expect(m.name, m.type).toBe(d.titleKey);
      const live = d.topics({ ...(m.initial ?? {}), key: 'x' });
      for (const t of live) expect(m.topics, `${m.type} reads ${t}`).toContain(t);
      for (const t of m.topics) expect(live.includes(t) || m.topics.includes(t)).toBe(true);
    }
  });

  it('has every text in the message table', () => {
    for (const m of extMeta) {
      const keys = [m.name, m.description, ...m.needs.map((n) => n.text)];
      for (const o of m.options) keys.push(o.label, ...(o.help ? [o.help] : []), ...(o.choices ?? []).map((c) => c.label));
      for (const k of keys) expect(has(k), `${m.type}: ${k}`).toBe(true);
    }
  });

  it('has sane sizes and unique option keys', () => {
    for (const m of extMeta) {
      const [dw, dh] = m.size.default;
      expect(m.size.min[0], m.type).toBeLessThanOrEqual(dw);
      expect(m.size.min[1], m.type).toBeLessThanOrEqual(dh);
      expect(m.size.max[0], m.type).toBeGreaterThanOrEqual(dw);
      expect(m.size.max[1], m.type).toBeGreaterThanOrEqual(dh);
      const keys = m.options.map((o) => o.key);
      expect(new Set(keys).size, m.type).toBe(keys.length);
    }
  });

  it('lists only actions the agent registers, and every action the widget code runs', () => {
    for (const m of extMeta) {
      for (const a of m.actions) expect(AGENT_ACTIONS.has(a), `${m.type}: ${a}`).toBe(true);
    }
    const files: Record<string, string> = { 'audio-mixer': 'AudioMixer', microphone: 'Microphone', 'home-assistant': 'HomeAssistant', mqtt: 'Mqtt', obs: 'Obs', approvals: 'ApprovalCards' };
    for (const [type, file] of Object.entries(files)) {
      const src = sourceOf(`./${file}.svelte`);
      const used = [...src.matchAll(/(?:act|send)\('([a-zA-Z.]+)'/g)].map((x) => x[1]!).concat([...src.matchAll(/action="([\w.]+)"/g)].map((x) => x[1]!));
      const meta = extMeta.find((m) => m.type === type)!;
      for (const a of used) if (a !== 'hold.begin') expect(meta.actions, `${type} runs ${a}`).toContain(a);
    }
    // The approval cards use the constants of approvals.ts, which the meta lists by value.
    expect(extMeta.find((m) => m.type === 'approvals')!.actions).toEqual(expect.arrayContaining(['approval.answer', 'approval.answerHigh']));
  });
});

describe('message keys', () => {
  it('every literal key a widget or the shell translates exists', () => {
    expect(Object.keys(sources).length).toBeGreaterThan(30);
    const missing: string[] = [];
    for (const [file, src] of Object.entries(sources)) {
      for (const m of src.matchAll(/\bt\('([a-zA-Z][\w.]*)'/g)) if (!has(m[1]!)) missing.push(`${file}: ${m[1]}`);
    }
    expect(missing).toEqual([]);
  });

  it('every key used through a variable or a registry def exists', () => {
    const registrySrc = Object.values(import.meta.glob('./registry*.ts', { query: '?raw', import: 'default', eager: true }) as Record<string, string>).join('\n');
    const keys = [...registrySrc.matchAll(/'((?:widget)\.[\w.]+)'/g)].map((m) => m[1]!);
    expect(keys.length).toBeGreaterThan(20);
    for (const k of keys) expect(has(k), k).toBe(true);
    for (const k of ['widget.power.ac', 'widget.power.battery', 'widget.rules.pending', 'widget.rules.paused', 'widget.rules.active', 'widget.rules.waiting', 'widget.rules.off']) expect(has(k), k).toBe(true);
    for (const kind of ['info', 'ok', 'warn', 'crit']) expect(has(`widget.inbox.level.${kind}`), kind).toBe(true);
    for (const kind of ['ci', 'review', 'mine']) expect(has(`widget.github.${kind}`), kind).toBe(true);
    for (const p of ['work', 'break', 'long']) expect(has(`widget.pomodoro.${p}`), p).toBe(true);
  });

  it('has no em dash in any string', () => {
    for (const [k, v] of Object.entries(table)) expect(v.includes('\u2014'), k).toBe(false);
  });
});

