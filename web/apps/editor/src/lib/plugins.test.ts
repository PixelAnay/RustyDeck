import { describe, expect, it } from 'vitest';
import { canApprove, hasNewPermissions, parseInstallOutcome, parsePluginList, parseReview, reviewLines, stateOf, type Plugin } from './plugins';

const review = (over: Record<string, unknown> = {}) => ({
  id: 'obs',
  name: 'OBS',
  version: '1.0.0',
  author: 'a',
  license: 'MIT',
  description: 'd',
  kind: 'declarative',
  runsCode: false,
  warnings: ['It only contacts the listed hosts.'],
  hosts: [],
  reads: [],
  topics: [],
  actions: [],
  settings: [],
  secrets: [],
  widgets: [],
  hash: 'h1',
  enabled: false,
  approved: false,
  disabledReason: null,
  ...over
});
const plugin = (over: Record<string, unknown> = {}): Plugin => parseReview(review(over))!;

describe('review lines', () => {
  it('says plainly when a plugin runs code and what it contacts', () => {
    const p = plugin({
      kind: 'process',
      runsCode: true,
      hosts: ['127.0.0.1:4455'],
      reads: ['media.now'],
      actions: [{ id: 'obs.setScene', action: 'setScene', label: 'Scene', risk: 'confirm' }],
      secrets: ['password']
    });
    const lines = reviewLines(p);
    expect(lines[0]).toMatchObject({ text: 'pl.rev.runsCode', tone: 'warn' });
    expect(lines.map((l) => l.text)).toEqual(['pl.rev.runsCode', 'pl.rev.network', 'pl.rev.reads', 'pl.rev.actionRisky', 'pl.rev.secret']);
  });
  it('states the safe case too', () => {
    expect(reviewLines(plugin()).map((l) => l.text)).toEqual(['pl.rev.noCode', 'pl.rev.noNetwork']);
    expect(reviewLines(plugin({ actions: [{ id: 'a', risk: 'safe' }] })).map((l) => l.text)).toContain('pl.rev.action');
  });
});

describe('state and approval', () => {
  it('derives off, on and changed from the agent flags', () => {
    expect(stateOf(plugin())).toBe('disabled');
    expect(stateOf(plugin({ enabled: true }))).toBe('enabled');
    expect(stateOf(plugin({ disabledReason: 'the files changed' }))).toBe('changed');
  });
  it('needs an explicit tick for code, and is not offered for a plugin that is on', () => {
    const code = plugin({ kind: 'command' });
    expect(code.runsCode).toBe(true);
    expect(canApprove(code, false)).toBe(false);
    expect(canApprove(code, true)).toBe(true);
    expect(canApprove(plugin(), false)).toBe(true);
    expect(canApprove(plugin({ enabled: true }), true)).toBe(false);
  });
  it('knows when an update asks for more', () => {
    const none = { addedHosts: [], addedReads: [], addedActions: [], nowRunsCode: false };
    expect(hasNewPermissions(none)).toBe(false);
    expect(hasNewPermissions({ ...none, addedHosts: ['b:2'] })).toBe(true);
    expect(hasNewPermissions({ ...none, nowRunsCode: true })).toBe(true);
  });
});

describe('parsing', () => {
  it('reads the list with the running ids and skips entries without a hash', () => {
    const list = parsePluginList({ plugins: [review(), review({ id: 'nohash', hash: '' }), { name: 'no id' }, 3], running: ['obs'] });
    expect(list?.plugins.map((p) => p.id)).toEqual(['obs']);
    expect(list?.plugins[0]?.running).toBe(true);
    expect(parsePluginList({})).toBeNull();
  });
  it('reads an install outcome with its permission diff', () => {
    expect(parseInstallOutcome({ id: 'obs', updated: true, review: review(), diff: { addedHosts: ['b:2'], nowRunsCode: true } })).toEqual({
      id: 'obs',
      updated: true,
      diff: { addedHosts: ['b:2'], addedReads: [], addedActions: [], nowRunsCode: true }
    });
    expect(parseInstallOutcome({ updated: true })).toBeNull();
  });
});
