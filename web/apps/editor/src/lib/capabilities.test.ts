import { describe, expect, it } from 'vitest';
import { t } from './i18n';
import { CAP_NAME, WIDGET_NEEDS, badgeFor, capName, explainText, parseCaps, shortcutNeeds, widgetsAffected } from './capabilities';
import { DEMO_CAPS } from './mock-automation';
import { newShortcut } from './shortcuts';

describe('caps topic', () => {
  it('merges the available names with the details, missing capabilities first', () => {
    const caps = parseCaps(DEMO_CAPS)!;
    expect(caps.slice(0, 2).map((c) => c.id)).toEqual(['input.text', 'sys.gpu.nvidia']);
    expect(caps.find((c) => c.id === 'audio.perApp')).toEqual({ id: 'audio.perApp', available: true, reason: null });
    expect(caps.find((c) => c.id === 'sys.gpu.nvidia')?.reason).toContain('NVIDIA');
    expect(parseCaps(null)).toBeNull();
    expect(parseCaps({ caps: ['a', 3], details: { b: 'x', c: { available: false, reason: '  ' } } })).toEqual([
      { id: 'c', available: false, reason: null },
      { id: 'a', available: true, reason: null }
    ]);
  });
  it('lets the details override a name that is also listed as available', () => {
    expect(parseCaps({ caps: ['x'], details: { x: { available: false, reason: 'no' } } })).toEqual([{ id: 'x', available: false, reason: 'no' }]);
  });
});

describe('badges and explanations', () => {
  it('gives each state a badge and the agent reason first', () => {
    expect(badgeFor({ available: true })).toEqual({ tone: 'ok', label: 'cap.state.available' });
    expect(badgeFor({ available: false }).tone).toBe('muted');
    expect(explainText({ id: 'x', available: false, reason: 'Needs an NVIDIA card.' })).toBe('Needs an NVIDIA card.');
    expect(explainText({ id: 'x', available: false, reason: null })).toBe(t('cap.explain.unavailable'));
    expect(explainText({ id: 'x', available: true, reason: null })).toBe(t('cap.explain.available'));
  });
  it('names every capability the agent can report, in words with no dash', () => {
    for (const [id, key] of Object.entries(CAP_NAME)) {
      expect(capName(id), id).toBe(t(key));
      expect(t(key)).not.toContain('\u2014');
    }
    expect(capName('audio.perApp')).toBe('Volume per app');
    expect(capName('vendor.thing')).toBe('vendor.thing');
  });
});

describe('what a missing capability empties', () => {
  it('lists the widgets and ignores capabilities the agent did not mention', () => {
    const list = widgetsAffected([
      { id: 'audio.perApp', available: false, reason: 'no' },
      { id: 'sys.privacy', available: true, reason: null },
      { id: 'sys.gpu.nvidia', available: false, reason: null }
    ]);
    expect(list).toEqual([
      { type: 'audio-mixer', capability: 'audio.perApp', reason: 'no' },
      { type: 'gpu', capability: 'sys.gpu.nvidia', reason: null }
    ]);
    expect(widgetsAffected([])).toEqual([]);
  });
  it('covers the widgets that depend on a capability', () => {
    for (const id of ['audio-mixer', 'microphone', 'on-air', 'processes', 'gpu', 'pc-apps', 'power']) expect(WIDGET_NEEDS[id], id).toBeDefined();
  });
});

describe('shortcut needs', () => {
  it('names the capability each kind and step relies on', () => {
    expect(shortcutNeeds({ ...newShortcut('keys', []) })).toEqual(['input.keys']);
    expect(shortcutNeeds({ ...newShortcut('text', []) })).toEqual(['input.text']);
    expect(shortcutNeeds({ ...newShortcut('launch', []) })).toEqual(['launch.program']);
    const macro = { ...newShortcut('macro', []), steps: [{ kind: 'keys' as const, value: 'F13' }, { kind: 'text' as const, value: 'x' }, { kind: 'wait' as const, value: '5' }, { kind: 'keys' as const, value: 'F14' }] };
    expect(shortcutNeeds(macro)).toEqual(['input.keys', 'input.text']);
    const toggle = { ...newShortcut('toggle', []), on: [{ kind: 'launch' as const, value: 'C:\\a.exe' }], off: [{ kind: 'keys' as const, value: 'F13' }] };
    expect(shortcutNeeds(toggle)).toEqual(['launch.program', 'input.keys']);
  });
});
