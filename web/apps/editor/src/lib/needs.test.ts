import { describe, expect, it } from 'vitest';
import { WIDGET_NEEDS, parseCaps } from './capabilities';
import { manifests } from './catalog';
import { t } from './i18n';
import { DEMO_CAPS } from './mock-automation';
import { capStatus, needRoute } from './needs';
import { widgetRows } from './widget-list';
import type { EWidget } from './layout';

const caps = parseCaps(DEMO_CAPS)!;

describe('capStatus', () => {
  it('says nothing without a payload or for widgets that need no capability', () => {
    expect(capStatus('volume', null)).toBeNull();
    expect(capStatus('clock', caps)).toBeNull();
  });
  it('is ok when every needed capability is available', () => {
    expect(capStatus('now-playing', caps)).toEqual({ state: 'ok' });
    expect(capStatus('volume', caps)).toEqual({ state: 'ok' });
  });
  it('carries the agent reason when a capability is missing', () => {
    const s = capStatus('gpu', caps);
    expect(s?.state).toBe('unavailable');
    if (s?.state === 'unavailable') {
      expect(s.issues).toHaveLength(1);
      expect(s.issues[0]!.reason).toContain('NVIDIA');
    }
  });
  it('falls back to a plain reason and ignores capabilities the agent does not mention', () => {
    const s = capStatus('volume', parseCaps({ caps: [], details: { 'audio.master': { available: false } } })!);
    expect(s).toEqual({ state: 'unavailable', issues: [{ id: 'audio.master', name: 'Main volume', reason: t('cap.explain.unavailable') }] });
    expect(capStatus('volume', parseCaps({ caps: ['media.control'] })!)).toEqual({ state: 'ok' });
  });
  it('covers every widget type listed in WIDGET_NEEDS with a known manifest', () => {
    const types = new Set(manifests.map((m) => m.type));
    for (const type of Object.keys(WIDGET_NEEDS)) expect(types.has(type)).toBe(true);
  });
});

describe('needRoute', () => {
  it('links setup needs to the page that meets them', () => {
    expect(needRoute({ text: 'need.plugin' })?.path).toBe('/plugins');
    expect(needRoute({ text: 'need.weather' })?.path).toBe('/settings');
    expect(needRoute({ text: 'need.actions' })?.path).toBe('/automation');
  });
  it('has no link for needs filled in on the widget itself', () => {
    expect(needRoute({ text: 'need.text' })).toBeNull();
    expect(needRoute({ text: 'need.media' })).toBeNull();
  });
});

describe('chip text', () => {
  it('does not claim the user must grant access', () => {
    expect(t('badge.permission')).toBe('Uses this PC');
  });
});

describe('widgetRows', () => {
  const w = (id: string, type: string, label?: string): EWidget => ({
    id,
    type,
    at: { x: 1, y: 1, w: 4, h: 3 },
    show: 'both',
    options: label ? { label } : {}
  });
  it('lists widgets in stored order with name and size hint', () => {
    const rows = widgetRows([w('a', 'clock'), w('b', 'metric', 'CPU'), w('c', 'mystery')], (x) => (typeof x.options.label === 'string' ? x.options.label : x.type));
    expect(rows.map((r) => r.id)).toEqual(['a', 'b', 'c']);
    expect(rows[1]).toMatchObject({ name: 'CPU', hint: 'Metric, 4 by 3 cells' });
    expect(rows[2]!.manifest).toBeUndefined();
    expect(rows[2]!.hint).toBe('mystery, 4 by 3 cells');
  });
  it('is empty for a page without widgets', () => {
    expect(widgetRows([], () => '')).toEqual([]);
  });
});
