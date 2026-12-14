import { describe, expect, it } from 'vitest';
import {
  conditions,
  examples,
  isPaused,
  newCondition,
  newRule,
  parseRules,
  parseRuleTest,
  parseRulesState,
  pauseMinutesLeft,
  ruleFromExample,
  sentence,
  validateRule,
  type Rule
} from './rules';

const cpuRule = (over: Partial<Rule> = {}): Rule => ({
  ...newRule([]),
  when: [{ type: 'cpu_above', value: 90 }],
  forSecs: 15,
  then: [{ type: 'goto_page', text: 'system', seconds: 0 }],
  ...over
});
const titles = (id: string) => (id === 'system' ? 'System' : id);

describe('sentences', () => {
  it('reads like the blueprint example', () => {
    expect(sentence(cpuRule(), titles)).toBe('When CPU is above 90 % for 15 s, show page System.');
  });
  it('joins conditions and actions', () => {
    const r = cpuRule({ mode: 'any', forSecs: 0, when: [{ type: 'mic_in_use' }, { type: 'camera_in_use' }], then: [{ type: 'notify', text: 'Hi' }, { type: 'night_mode', on: false }] });
    expect(sentence(r)).toBe('When the microphone is in use or the camera is in use, notify "Hi", then turn night mode off.');
  });
  it('shows a countdown, push values and comparisons', () => {
    const r = cpuRule({
      forSecs: 0,
      when: [{ type: 'push_compare', text: 'build', op: 'eq', compareTo: 'failed' }],
      then: [{ type: 'goto_page', text: 'ci', seconds: 5 }, { type: 'set_push', text: 'flag', value: '1' }]
    });
    expect(sentence(r)).toBe('When build is failed, show page ci after 5 s, then set flag to 1.');
  });
  it('is empty for an unfinished rule and keeps unknown condition ids', () => {
    expect(sentence(cpuRule({ when: [] }))).toBe('');
    expect(sentence(cpuRule({ forSecs: 0, when: [{ type: 'ai.session_waiting' }], then: [{ type: 'notify', text: 'x' }] }))).toBe('When ai.session_waiting, notify "x".');
  });
  it('has a plain phrase and no em dash for every condition', () => {
    for (const spec of conditions) {
      const r = cpuRule({ forSecs: 0, when: [newCondition(spec.type)], then: [{ type: 'night_mode', on: true }] });
      const text = sentence(r);
      expect(text, spec.type).not.toBe('');
      expect(text).not.toContain('\u2014');
      expect(text).not.toMatch(/\{\w+\}/);
    }
  });
});

describe('validation', () => {
  const fields = (r: Rule) => validateRule(r).map((p) => p.field);
  it('accepts a complete rule', () => {
    expect(validateRule(cpuRule())).toEqual([]);
  });
  it('needs a condition and an action', () => {
    expect(fields(cpuRule({ when: [] }))).toEqual(['when']);
    expect(fields(cpuRule({ then: [] }))).toEqual(['then']);
  });
  it('limits conditions to 20 and checks ranges', () => {
    expect(fields(cpuRule({ when: Array.from({ length: 21 }, () => newCondition('media_playing')) }))).toEqual(['when']);
    expect(fields(cpuRule({ when: [{ type: 'cpu_above', value: 150 }] }))).toEqual(['when']);
    expect(fields(cpuRule({ when: [{ type: 'time_between', from: '25:00', to: '07:00' }] }))).toEqual(['when']);
    expect(fields(cpuRule({ when: [{ type: 'app_in_front', text: ' ' }] }))).toEqual(['when']);
  });
  it('needs a target for actions except night mode, and sane durations', () => {
    expect(fields(cpuRule({ then: [{ type: 'run_shortcut', text: '' }] }))).toEqual(['then']);
    expect(fields(cpuRule({ then: [{ type: 'night_mode', on: true }] }))).toEqual([]);
    expect(fields(cpuRule({ forSecs: 4000 }))).toEqual(['for']);
    expect(fields(cpuRule({ cooldownSecs: -1 }))).toEqual(['cooldown']);
  });
});

describe('examples', () => {
  it('are valid, readable rules', () => {
    expect(examples.length).toBeGreaterThanOrEqual(4);
    for (const ex of examples) {
      const rule = ruleFromExample(ex, []);
      expect(validateRule(rule), ex.id).toEqual([]);
      expect(sentence(rule), ex.id).not.toBe('');
    }
  });
  it('get a fresh id each time', () => {
    const first = ruleFromExample(examples[0]!, []);
    expect(ruleFromExample(examples[0]!, [first]).id).not.toBe(first.id);
    expect(newRule([first]).id).not.toBe(first.id);
  });
});

describe('files and pausing', () => {
  it('reads the rules section and keeps unknown conditions', () => {
    const file = parseRules({
      schema: 1,
      pausedUntil: 5000,
      rules: [{ id: 'r1', enabled: false, when: [{ type: 'github.ci_failed' }, 3], then: [{ type: 'notify', text: 'x' }, { type: 'format_disk' }], forSecs: 'x' }, { name: 'no id' }]
    });
    expect(file.rest).toEqual({ schema: 1, pausedUntil: 5000 });
    expect(file.rules).toHaveLength(1);
    expect(file.rules[0]).toMatchObject({ enabled: false, forSecs: 0, when: [{ type: 'github.ci_failed' }], then: [{ type: 'notify', text: 'x' }] });
  });
  it('computes the pause window', () => {
    expect(isPaused({ pausedUntil: null }, 1000)).toBe(false);
    expect(isPaused({ pausedUntil: 2000 }, 1000)).toBe(true);
    expect(isPaused({ pausedUntil: 1000 }, 1000)).toBe(false);
    expect(pauseMinutesLeft({ pausedUntil: 1000 + 61_000 }, 1000)).toBe(2);
    expect(pauseMinutesLeft({ pausedUntil: null }, 1000)).toBe(0);
  });
  it('reads test results and refuses malformed ones', () => {
    expect(parseRuleTest({ wouldFire: true, conditions: [true, null, 'x'] })).toEqual({ wouldFire: true, conditions: [true, null, null] });
    expect(parseRuleTest({ wouldFire: 'yes' })).toBeNull();
  });
});

describe('rules.state', () => {
  it('reads the live state with the error map', () => {
    const state = parseRulesState({
      paused: true,
      pausedUntil: 9000,
      rules: [{ id: 'a', active: true, pending: false, lastFiredMs: 5 }, { id: 'b', pending: true }, { nope: 1 }],
      errors: { a: 'shortcut not found' }
    });
    expect(state).toEqual({
      paused: true,
      pausedUntil: 9000,
      statuses: [
        { id: 'a', active: true, pending: false, lastFiredMs: 5 },
        { id: 'b', active: false, pending: true, lastFiredMs: null }
      ],
      errors: ['a: shortcut not found']
    });
    expect(parseRulesState({ errors: ['x'] })?.errors).toEqual(['x']);
    expect(parseRulesState(null)).toBeNull();
  });
});
