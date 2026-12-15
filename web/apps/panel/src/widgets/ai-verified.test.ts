// The AI session widgets against payloads built exactly like the plugin producers build them
// (crates/rd-plugins/src/ai/claude.rs `sessions` and `quota`, codex.rs `sessions` and `quota`; docs/PLUGINS.md section 10).
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { preloadWidgets, settled, snap } from './harness';
import { cfg, cleanAll, show } from './ext-test-kit';
import { aiQuota, aiRows } from './ai';

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

const NOW = 1_700_000_000_000;
const big = { x: 0, y: 0, w: 6, h: 6 };

// Claude Code: id and project come from the log, `model` and `lastTool` are null until seen, `updatedAt` is file mtime in ms.
const CLAUDE_SESSIONS = {
  provider: 'claude-code',
  active: 2,
  sessions: [
    { id: 'c-1', project: 'rustydeck', model: 'claude-sonnet-4', status: 'tool', lastTool: 'Bash', updatedAt: NOW - 5_000, messages: 12, tokens: { input: 100, output: 50, cacheRead: 7, cacheWrite: 3 } },
    { id: 'c-2', project: 'docs', model: 'claude-opus-4', status: 'waiting', lastTool: null, updatedAt: NOW - 60_000, messages: 4, tokens: { input: 1, output: 1, cacheRead: 0, cacheWrite: 0 } },
    { id: 'c-3', project: '', model: null, status: 'idle', lastTool: null, updatedAt: NOW - 3_600_000, messages: 0, tokens: { input: 0, output: 0, cacheRead: 0, cacheWrite: 0 } }
  ]
};
// No tokenLimit set: limit and percent are null, `counted` is input + output + cacheWrite.
const CLAUDE_QUOTA_NO_LIMIT = { provider: 'claude-code', estimate: true, windowHours: 5, requests: 9, tokens: { input: 110, output: 55, cacheRead: 3, cacheWrite: 7 }, counted: 172, limit: null, percent: null, resetsAt: NOW + 3_600_000 };
const CLAUDE_QUOTA_LIMIT = { ...CLAUDE_QUOTA_NO_LIMIT, limit: 1720, percent: 10 };

// Codex: session ids lose the `rollout-` prefix, tokens come as totalTokens and contextWindow.
const CODEX_SESSIONS = {
  provider: 'codex',
  active: 1,
  sessions: [{ id: 'abc-123', project: 'rustydeck', model: 'gpt-5-codex', status: 'working', lastTool: 'shell', updatedAt: NOW - 2_000, totalTokens: 41_000, contextWindow: 272_000 }]
};
const CODEX_QUOTA = {
  provider: 'codex',
  estimate: false,
  reportedAt: NOW - 1000,
  primary: { usedPercent: 12.5, windowMinutes: 300, resetsAt: 1_797_999_999_000 },
  secondary: { usedPercent: 40, windowMinutes: 10_080, resetsAt: 1_797_999_999_000 }
};

describe('pure helpers on producer payloads', () => {
  it('rows: waiting first, project falls back to the id, unknown status is null', () => {
    const rows = aiRows(CLAUDE_SESSIONS);
    expect(rows.map((r) => r.id)).toEqual(['c-2', 'c-1', 'c-3']);
    expect(rows[2]).toMatchObject({ project: 'c-3', model: null, status: 'idle', lastTool: null });
    expect(rows[1]).toMatchObject({ lastTool: 'Bash', updatedMs: NOW - 5_000 });
    expect(aiRows({ sessions: [{ id: 'x', status: 'sleeping' }] })[0]?.status).toBeNull();
    expect(aiRows(CODEX_SESSIONS)[0]).toMatchObject({ id: 'abc-123', model: 'gpt-5-codex', status: 'working' });
  });

  it('claude quota: tokens only without a limit, percent with one', () => {
    expect(aiQuota('ai-claude-code', CLAUDE_QUOTA_NO_LIMIT)).toMatchObject({ percent: null, tokens: 172, hours: 5, estimate: true, resetsMs: NOW + 3_600_000 });
    expect(aiQuota('ai-claude-code', CLAUDE_QUOTA_LIMIT)).toMatchObject({ percent: 10, estimate: true });
  });

  it('codex quota: primary window in hours, secondary when the primary has no figure', () => {
    expect(aiQuota('ai-codex', CODEX_QUOTA)).toMatchObject({ percent: 12.5, hours: 5, estimate: false, resetsMs: 1_797_999_999_000 });
    const nullPrimary = { ...CODEX_QUOTA, primary: { usedPercent: null, windowMinutes: 300, resetsAt: null } };
    expect(aiQuota('ai-codex', nullPrimary)).toMatchObject({ percent: 40, hours: 168 });
    expect(aiQuota('ai-codex', { ...CODEX_QUOTA, primary: null, secondary: null })).toBeNull();
  });
});

describe('ai-claude-code widget', () => {
  it('shows sessions and the token count when no limit is set', async () => {
    const w = await show(cfg('ai-claude-code', {}, big));
    snap(w.ws, 'plugin.ai-claude-code.sessions', CLAUDE_SESSIONS);
    snap(w.ws, 'plugin.ai-claude-code.quota', CLAUDE_QUOTA_NO_LIMIT);
    await settled();
    const t = w.text();
    expect(t).toContain('rustydeck');
    expect(t).toContain('claude-sonnet-4 - using Bash');
    expect(t).toContain('Running a tool');
    expect(t).toContain('Waiting for you');
    expect(t).toContain('172 tokens in the last 5 h');
    expect(w.q('.bar')).toBeNull();
    expect(w.deps.attention).toHaveBeenCalledWith('ai-claude-code-1', true);
  });

  it('shows the estimate bar when a limit is set', async () => {
    const w = await show(cfg('ai-claude-code', {}, big));
    snap(w.ws, 'plugin.ai-claude-code.sessions', CLAUDE_SESSIONS);
    snap(w.ws, 'plugin.ai-claude-code.quota', CLAUDE_QUOTA_LIMIT);
    await settled();
    expect(w.text()).toContain('About 10 % of your limit in the last 5 h (estimate)');
    expect(w.q('.bar')).not.toBeNull();
  });
});

describe('ai-codex widget', () => {
  it('shows the Codex session and the reported primary window', async () => {
    const w = await show(cfg('ai-codex', {}, big));
    snap(w.ws, 'plugin.ai-codex.sessions', CODEX_SESSIONS);
    snap(w.ws, 'plugin.ai-codex.quota', CODEX_QUOTA);
    await settled();
    const t = w.text();
    expect(t).toContain('rustydeck');
    expect(t).toContain('gpt-5-codex');
    expect(t).toContain('Working');
    expect(t).toMatch(/13 % of your limit used in the last 5 h/);
    expect(w.ws.last('sub')).toBeDefined();
  });

  it('keeps showing sessions while the quota is unavailable', async () => {
    const w = await show(cfg('ai-codex', {}, big));
    snap(w.ws, 'plugin.ai-codex.sessions', CODEX_SESSIONS);
    w.ws.push({ t: 'gone', topic: 'plugin.ai-codex.quota', reason: 'Codex has not reported its limits yet' });
    await settled();
    expect(w.text()).toContain('rustydeck');
    expect(w.text()).not.toContain('of your limit');
  });
});
