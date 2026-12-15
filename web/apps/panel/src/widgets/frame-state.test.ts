// What a widget frame says when the PC gives no data, and the widgets added for the owner's report: AI sessions and the
// settings that reach widgets (clock, temperature unit).
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { createFormatters } from '@rustydeck/sdk';
import WidgetHost from './WidgetHost.svelte';
import { gone, makeDeps, mountInto, preloadWidgets, settled, snap } from './harness';
import { cfg, cleanAll, cleanups, show } from './ext-test-kit';
import { aiQuota, aiRows, toMs } from './ai';
import { pushKey } from './push-key';
import { reasonMessage, waitingHint } from './frame-hints';

// A short wait, so a topic that never publishes shows its explanation within the test.
vi.mock('./frame-wait', () => ({ WAIT_MS: 250 }));

beforeAll(preloadWidgets, 60_000);
afterEach(cleanAll);

const later = (ms = 600): Promise<void> => new Promise((r) => setTimeout(r, ms));

describe('a topic that never publishes', () => {
  it.each([
    ['weather', {}, /no weather source set up yet/],
    ['forecast', {}, /no weather source set up yet/],
    ['value', { key: 'build' }, /webhook or a rule/],
    ['ai-claude-code', {}, /Turn the plugin on/],
    ['inbox', {}, /Check that RustyDeck is running/]
  ])('%s names the cause and the next step instead of waiting forever', async (type, options, hint) => {
    const w = await show(cfg(type, options));
    expect(w.state()).toBe('loading');
    await later();
    await settled();
    expect(w.state()).toBe('unavailable');
    expect(w.text()).toContain('has not received data from the PC yet.');
    expect(w.text()).toMatch(hint);
  });

  it('does not blame the widget while the PC is unreachable', async () => {
    const w = await show(cfg('weather'), true);
    await later();
    await settled();
    expect(w.state()).toBe('loading');
  });

  it('shows the value as soon as it arrives after the explanation', async () => {
    const w = await show(cfg('weather'));
    await later();
    await settled();
    expect(w.state()).toBe('unavailable');
    snap(w.ws, 'weather.now', { tempC: 21, condition: 'clear' });
    await settled();
    expect(w.state()).toBe('live');
  });
});

describe('integrations that are off or set up wrongly', () => {
  it.each([
    ['home-assistant', 'ha.entities'],
    ['mqtt', 'mqtt.values'],
    ['obs', 'obs.state'],
    ['github', 'github.state'],
    ['calendar', 'calendar.agenda'],
    ['feeds', 'feeds.items']
  ])('%s says it is turned off and where to turn it on', async (type, topic) => {
    const w = await show(cfg(type));
    gone(w.ws, topic, 'not_configured');
    await settled();
    expect(w.state()).toBe('needs-setup');
    expect(w.text()).toContain('is turned off on the PC. Turn it on in the editor under Settings, Automation.');
  });

  it('says the setup is wrong for invalid_config', async () => {
    const w = await show(cfg('github'));
    gone(w.ws, 'github.state', 'invalid_config');
    await settled();
    expect(w.state()).toBe('needs-setup');
    expect(w.text()).toContain('is set up wrongly on the PC. Fix it in the editor');
  });

  it('names the platform need for Windows-only and NVIDIA-only widgets', async () => {
    const win = await show(cfg('power'));
    gone(win.ws, 'sys.power', 'not_supported');
    await settled();
    expect(win.text()).toContain('is not reported by this computer. It needs Windows on the PC.');
    cleanAll();
    const gpu = await show(cfg('gpu'));
    gone(gpu.ws, 'sys.gpu', 'not_supported');
    await settled();
    expect(gpu.text()).toContain('It needs an NVIDIA graphics card');
  });

  it('shows the sentence a plugin gives as its reason, as text', async () => {
    const w = await show(cfg('ai-claude-code'));
    gone(w.ws, 'plugin.ai-claude-code.sessions', 'Claude Code data was not found on this computer <b>x</b>');
    await settled();
    expect(w.state()).toBe('unavailable');
    expect(w.text()).toContain('Claude Code data was not found on this computer <b>x</b>');
    expect(w.q('b')).toBeNull();
  });

  it('weather says there is no weather source when the agent reports needs_setup', async () => {
    const w = await show(cfg('weather'));
    gone(w.ws, 'weather.now', 'needs_setup');
    await settled();
    expect(w.state()).toBe('needs-setup');
    expect(w.text()).toContain('has no weather source on the PC yet');
  });

  it('maps reason codes without a widget', () => {
    expect(reasonMessage('x', 'not_configured').key).toBe('frame.notConfigured');
    expect(reasonMessage('x', 'error').key).toBe('frame.unavailable');
    expect(reasonMessage('x', 'permission').key).toBe('frame.permission');
    expect(waitingHint('weather')).toBe('frame.hint.weather');
  });
});

describe('ai session widgets', () => {
  const sessions = {
    provider: 'claude-code',
    active: 2,
    sessions: [
      { id: 'a', project: 'rustydeck', model: 'opus', status: 'tool', lastTool: 'Bash', updatedAt: 1_699_999_940_000, messages: 4 },
      { id: 'b', project: 'website', model: 'sonnet', status: 'waiting', lastTool: null, updatedAt: 1_699_999_000_000 }
    ]
  };

  it('lists sessions, puts the one waiting for you first, and reads both topics', async () => {
    const w = await show(cfg('ai-claude-code'));
    expect(JSON.stringify(w.ws.last('sub'))).toContain('plugin.ai-claude-code.sessions');
    snap(w.ws, 'plugin.ai-claude-code.sessions', sessions);
    snap(w.ws, 'plugin.ai-claude-code.quota', { provider: 'claude-code', estimate: true, windowHours: 5, counted: 120000, percent: null, limit: null, resetsAt: 1_700_010_000_000 });
    await settled();
    expect(w.state()).toBe('live');
    const names = w.all('.row .name').map((e) => e.textContent);
    expect(names).toEqual(['website', 'rustydeck']);
    expect(w.text()).toContain('Waiting for you');
    expect(w.text()).toContain('using Bash');
    expect(w.text()).toContain('120,000 tokens in the last 5 h');
    expect(w.deps.attention).toHaveBeenCalledWith('ai-claude-code-1', true);
  });

  it('draws the percent for a limit, and Codex reports its own window', async () => {
    const w = await show(cfg('ai-codex'));
    snap(w.ws, 'plugin.ai-codex.sessions', { provider: 'codex', active: 0, sessions: [] });
    snap(w.ws, 'plugin.ai-codex.quota', { provider: 'codex', estimate: false, primary: { usedPercent: 42.4, windowMinutes: 300, resetsAt: 1_700_010_000_000 }, secondary: null });
    await settled();
    expect(w.text()).toContain('No sessions in the last 24 hours');
    expect(w.text()).toContain('42 % of your limit used in the last 5 h');
    expect(w.q('.bar')).not.toBeNull();
  });

  it('keeps showing sessions when the quota topic is unavailable', async () => {
    const w = await show(cfg('ai-codex'));
    snap(w.ws, 'plugin.ai-codex.sessions', { sessions: [{ id: 'x', project: 'p', status: 'idle' }] });
    gone(w.ws, 'plugin.ai-codex.quota', 'Codex has not reported its limits yet');
    await settled();
    expect(w.state()).toBe('live');
    expect(w.text()).toContain('Idle');
  });

  it('parses payloads defensively', () => {
    expect(aiRows(null)).toEqual([]);
    expect(aiRows({ sessions: [{ id: 'a', status: 'weird', updatedAt: 'x' }, { project: 'no id' }, 5] })).toEqual([
      { id: 'a', project: 'a', model: null, status: null, lastTool: null, updatedMs: null }
    ]);
    expect(toMs(1_700_000_000)).toBe(1_700_000_000_000);
    expect(toMs(0)).toBeNull();
    expect(aiQuota('ai-claude-code', {})).toBeNull();
    expect(aiQuota('ai-codex', { primary: null })).toBeNull();
    expect(aiQuota('ai-claude-code', { counted: 10, percent: 150, windowHours: 5 })?.percent).toBe(100);
  });
});

describe('push values', () => {
  it('normalizes the key the way the agent does', () => {
    expect(pushKey('  Build.Status ')).toBe('build.status');
    expect(pushKey('has space')).toBeNull();
    expect(pushKey('')).toBeNull();
    expect(pushKey(4)).toBeNull();
    expect(pushKey('x'.repeat(65))).toBeNull();
  });

  it('subscribes to the lower case key and explains a key the agent would refuse', async () => {
    const ok = await show(cfg('value', { key: 'Build.Status' }));
    expect(JSON.stringify(ok.ws.last('sub'))).toContain('push.build.status');
    cleanAll();
    const bad = await show(cfg('value', { key: 'has space' }));
    expect(bad.state()).toBe('needs-setup');
    expect(bad.text()).toContain('The key can use letters, digits');
  });
});

describe('the owner settings reach widgets', () => {
  async function withPrefs(type: string, prefs: { hour12?: boolean; tempUnit?: 'C' | 'F' }, options: Record<string, unknown> = {}) {
    const env = makeDeps();
    env.deps.fmt = createFormatters('en-US', env.deps.i18n.t, () => 1_700_000_000_000, () => prefs);
    const m = mountInto(WidgetHost, { cfg: cfg(type, options), deps: env.deps, cellPx: 64, orientation: 'landscape', offline: false });
    cleanups.push(m.destroy);
    await settled();
    return { ...env, text: () => m.target.textContent ?? '' };
  }

  it('weather follows units from the settings, and an explicit widget unit wins', async () => {
    const f = await withPrefs('weather', { tempUnit: 'F' });
    snap(f.ws, 'weather.now', { tempC: 20, condition: 'clear' });
    await settled();
    expect(f.text()).toMatch(/68\s*°F/);
    cleanAll();
    const c = await withPrefs('weather', { tempUnit: 'F' }, { units: 'C' });
    snap(c.ws, 'weather.now', { tempC: 20, condition: 'clear' });
    await settled();
    expect(c.text()).toMatch(/20\s*°C/);
  });

  it('a metric temperature follows units too, and says when the PC has no sensor', async () => {
    const f = await withPrefs('metric', { tempUnit: 'F' }, { metric: 'sys.cpu.tempC' });
    snap(f.ws, 'sys.cpu', { usage: 10, tempC: 50 });
    await settled();
    expect(f.text()).toMatch(/122\s*°F/);
    cleanAll();
    const n = await withPrefs('metric', {}, { metric: 'sys.cpu.tempC' });
    snap(n.ws, 'sys.cpu', { usage: 10, tempC: null });
    await settled();
    expect(n.text()).toContain('No temperature sensor reported by this PC');
  });

  it('the clock follows the 12 or 24 hour choice, and the widget option wins', async () => {
    const h24 = await withPrefs('clock', { hour12: false });
    expect(h24.text()).not.toMatch(/AM|PM/);
    cleanAll();
    const h12 = await withPrefs('clock', { hour12: true });
    expect(h12.text()).toMatch(/AM|PM/);
    cleanAll();
    const own = await withPrefs('clock', { hour12: true }, { hour12: false });
    expect(own.text()).not.toMatch(/AM|PM/);
  });
});