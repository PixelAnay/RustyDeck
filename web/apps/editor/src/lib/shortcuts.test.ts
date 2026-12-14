import { describe, expect, it } from 'vitest';
import {
  MAX_CYCLE,
  MAX_STEPS,
  TEST_ERROR_KEY,
  argList,
  delayMs,
  describeShortcut,
  isFullPath,
  isValidChord,
  newShortcut,
  parseActions,
  serializeActions,
  shortcutFromWire,
  shortcutToWire,
  toTestResult,
  uniqueShortcutId,
  validateShortcut,
  type Shortcut,
  type Step
} from './shortcuts';

const base = (over: Partial<Shortcut> = {}): Shortcut => ({ ...newShortcut('keys', []), id: 'sc_a', label: 'A', value: 'Ctrl+M', ...over });
const fields = (sc: Shortcut) => validateShortcut(sc).map((p) => p.field);
const keys = (value: string): Step => ({ kind: 'keys', value });
const wait = (ms: number): Step => ({ kind: 'wait', value: String(ms) });

describe('chords and paths', () => {
  it('accepts modifiers plus one key', () => {
    for (const ok of ['Ctrl+Shift+M', 'Alt+F4', 'Win+D', 'F13', 'ctrl+enter', 'PlayPause', '7']) expect(isValidChord(ok), ok).toBe(true);
  });
  it('rejects empty parts, repeats, a lone modifier and unknown keys', () => {
    for (const bad of ['', 'Ctrl+', 'Ctrl+Ctrl+M', 'Ctrl', 'Ctrl+Shift', 'Banana', 'F25', 'A+B']) expect(isValidChord(bad), bad).toBe(false);
  });
  it('wants a full path for programs', () => {
    expect(isFullPath('C:\\Windows\\notepad.exe')).toBe(true);
    expect(isFullPath('\\\\nas\\tools\\a.exe')).toBe(true);
    expect(isFullPath('notepad.exe')).toBe(false);
    expect(isFullPath('')).toBe(false);
  });
});

describe('validation', () => {
  it('requires a name of 1 to 40 characters', () => {
    expect(fields(base({ label: '  ' }))).toContain('label');
    expect(fields(base({ label: 'x'.repeat(41) }))).toContain('label');
    expect(fields(base())).toEqual([]);
  });
  it('checks each simple kind on its own value', () => {
    expect(fields(base({ kind: 'launch', value: '' }))).toEqual(['value']);
    expect(fields(base({ kind: 'launch', value: 'C:\\a.exe', cwd: 'rel' }))).toEqual(['cwd']);
    expect(fields(base({ kind: 'launch', value: 'C:\\a.exe', args: Array.from({ length: 33 }, () => 'x').join('\n') }))).toEqual(['args']);
    expect(fields(base({ kind: 'text', value: '' }))).toEqual(['value']);
    expect(fields(base({ kind: 'text', value: 'hello' }))).toEqual([]);
    expect(fields(base({ value: 'Banana' }))).toEqual(['value']);
  });
  it('limits a macro to 16 steps and 3 seconds of waiting', () => {
    const steps = (n: number) => Array.from({ length: n }, () => ({ kind: 'text' as const, value: 'x' }));
    expect(fields(base({ kind: 'macro', steps: [] }))).toEqual(['steps']);
    expect(fields(base({ kind: 'macro', steps: steps(MAX_STEPS) }))).toEqual([]);
    expect(fields(base({ kind: 'macro', steps: steps(MAX_STEPS + 1) }))).toEqual(['steps']);
    expect(delayMs([wait(2000), wait(1001)])).toBe(3001);
    expect(fields(base({ kind: 'macro', steps: [wait(2000), wait(1001)] }))).toEqual(['steps']);
    expect(fields(base({ kind: 'macro', steps: [wait(3000)] }))).toEqual([]);
    expect(fields(base({ kind: 'macro', steps: [wait(-1)] }))).toEqual(['steps']);
    expect(fields(base({ kind: 'macro', steps: [keys('nope')] }))).toEqual(['steps']);
  });
  it('needs at least two steps for a cycle and allows 32', () => {
    expect(fields(base({ kind: 'cycle', steps: [keys('F13')] }))).toEqual(['steps']);
    expect(fields(base({ kind: 'cycle', steps: [keys('F13'), keys('F14')] }))).toEqual([]);
    expect(fields(base({ kind: 'cycle', steps: Array.from({ length: MAX_CYCLE + 1 }, () => keys('F13')) }))).toEqual(['steps']);
  });
  it('needs steps for both sides of a toggle', () => {
    expect(fields(base({ kind: 'toggle', on: [keys('F13')], off: [keys('F14')] }))).toEqual([]);
    expect(fields(base({ kind: 'toggle', on: [keys('F13')], off: [] }))).toEqual(['off']);
    expect(fields(base({ kind: 'toggle', on: [], off: [] }))).toEqual(['on', 'off']);
  });
  it('checks the number range', () => {
    const num = (number: { min: number; max: number; step: number }) => base({ kind: 'number', steps: [{ kind: 'text', value: '{value}' }], number });
    expect(fields(num({ min: 0, max: 100, step: 5 }))).toEqual([]);
    expect(fields(num({ min: 10, max: 10, step: 1 }))).toEqual(['number']);
    expect(fields(num({ min: 0, max: 10, step: 0 }))).toEqual(['number']);
    expect(fields(num({ min: 0, max: 10, step: 11 }))).toEqual(['number']);
    expect(fields(num({ min: 0, max: Number.NaN, step: 1 }))).toEqual(['number']);
  });
});

describe('model helpers', () => {
  it('makes unique ids and blank shortcuts per kind', () => {
    expect(uniqueShortcutId('Mute mic!', [])).toBe('sc_mute_mic');
    expect(uniqueShortcutId('Mute mic!', [{ id: 'sc_mute_mic' }])).toBe('sc_mute_mic_2');
    expect(uniqueShortcutId('!!!', [])).toBe('sc_shortcut');
    expect(newShortcut('macro', []).steps).toHaveLength(1);
    expect(newShortcut('toggle', []).on).toHaveLength(1);
    expect(newShortcut('keys', []).steps).toEqual([]);
    expect(argList(' a \r\n\n b ')).toEqual(['a', 'b']);
  });
  it('describes each kind in one line', () => {
    expect(describeShortcut(base())).toBe('Presses Ctrl+M');
    expect(describeShortcut(base({ kind: 'macro', steps: [wait(1), wait(2)] }))).toBe('2 steps');
    expect(describeShortcut(base({ kind: 'toggle' }))).toBe('Switches between on and off');
    expect(describeShortcut(base({ kind: 'number', number: { min: 1, max: 9, step: 1 } }))).toBe('A number from 1 to 9');
    expect(describeShortcut(base({ kind: 'text', value: 'héllo' }))).toBe('Types 5 characters');
  });
});

describe('wire format', () => {
  it('writes each kind the way the agent reads it (docs/topics-m6.md)', () => {
    expect(shortcutToWire(base())).toEqual({ id: 'sc_a', label: 'A', risk: 'confirm', kind: 'keys', options: { keys: 'Ctrl+M' } });
    expect(shortcutToWire(base({ kind: 'launch', value: ' C:\\a.exe ', args: 'x\ny', cwd: 'C:\\w' })).options).toEqual({ program: 'C:\\a.exe', args: ['x', 'y'], cwd: 'C:\\w' });
    expect(shortcutToWire(base({ kind: 'macro', steps: [keys('F13'), { kind: 'text', value: 'hi' }, wait(50), { kind: 'launch', value: 'C:\\a.exe' }] })).options).toEqual({
      steps: [{ keys: 'F13' }, { text: 'hi' }, { delay_ms: 50 }, { launch: { program: 'C:\\a.exe', args: [] } }]
    });
    expect(shortcutToWire(base({ kind: 'toggle', initial: true, on: [keys('F13')], off: [keys('F14')] })).options).toEqual({ on: [{ keys: 'F13' }], off: [{ keys: 'F14' }], initial: true });
    expect(shortcutToWire(base({ kind: 'number', number: { min: 0, max: 9, step: 1 }, steps: [{ kind: 'text', value: '{value}' }] })).options).toEqual({
      min: 0,
      max: 9,
      step: 1,
      steps: [{ text: '{value}' }]
    });
  });
  it('reads what it wrote and keeps fields it does not edit', () => {
    const sc = base({ kind: 'cycle', value: '', steps: [keys('F13'), keys('F14')], extra: { enabled: false, max_per_sec: 2 } });
    const back = shortcutFromWire(shortcutToWire(sc));
    expect(back).toEqual(sc);
    expect(shortcutToWire(back!)).toMatchObject({ enabled: false, max_per_sec: 2 });
  });
  it('keeps entries the editor cannot show and writes them back untouched', () => {
    const grouped = { id: 'sc_g', kind: 'cycle', options: { steps: [[{ keys: 'F13' }, { keys: 'F14' }], { keys: 'F15' }] } };
    const builtin = { id: 'mic.mute', kind: 'builtin' };
    const file = parseActions({ version: 2, actions: [grouped, builtin, 7, { id: 'sc_k', label: 'K', kind: 'keys', risk: 'safe', options: { keys: 'F13' } }] });
    expect(file.shortcuts.map((s) => s.id)).toEqual(['sc_k']);
    expect(file.foreign).toHaveLength(3);
    expect(file.rest).toEqual({ version: 2 });
    const out = serializeActions(file) as { actions: unknown[]; version: number };
    expect(out.version).toBe(2);
    expect(out.actions.slice(0, 3)).toEqual([grouped, builtin, 7]);
    expect(parseActions(null)).toEqual({ rest: {}, foreign: [], shortcuts: [] });
  });
  it('refuses a launch step with arguments and a toggle side it cannot show', () => {
    expect(shortcutFromWire({ id: 'a', kind: 'macro', options: { steps: [{ launch: { program: 'C:\\a.exe', args: ['x'] } }] } })).toBeNull();
    expect(shortcutFromWire({ id: 'a', kind: 'toggle', options: { on: { keys: 'F13' }, off: [{ bogus: 1 }] } })).toBeNull();
    expect(shortcutFromWire({ id: 'a', kind: 'toggle', options: { on: { keys: 'F13' }, off: [{ keys: 'F14' }] } })?.on).toEqual([keys('F13')]);
  });
});

describe('test results', () => {
  it('maps the hub answer and has a message for each agent code', () => {
    expect(toTestResult({ ok: true })).toEqual({ ok: true });
    expect(toTestResult({ ok: false, code: 'timeout', message: 'slow' })).toEqual({ ok: false, code: 'timeout', message: 'slow' });
    for (const code of ['unknown_action', 'not_allowed', 'rate_limited', 'hold_required', 'invalid_args', 'not_available', 'failed', 'timeout', 'unreachable']) {
      expect(TEST_ERROR_KEY[code], code).toBeDefined();
    }
  });
});
