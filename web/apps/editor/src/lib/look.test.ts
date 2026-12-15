import { describe, expect, it } from 'vitest';
import { cleanAppearance, cssVars, parseAppearance, resolveAppearance, withField } from './appearance';
import { inheritedLook, lookContrast, widgetKey, withWidgetLook } from './look';

describe('new appearance keys', () => {
  it('keeps valid colors in lower case and drops bad ones', () => {
    expect(cleanAppearance({ accent: '#E0763A', text: '#fff', background: 'transparent' })).toEqual({ accent: '#e0763a', background: 'transparent' });
    expect(cleanAppearance({ background: '#112233', text: 'red', accent: 12 })).toEqual({ background: '#112233' });
    expect(cleanAppearance({ background: 'url(x)' })).toEqual({});
  });
  it('clamps opacity and valueScale and checks align and titles', () => {
    expect(cleanAppearance({ opacity: 5, valueScale: 900, align: 'center', titles: false })).toEqual({ opacity: 20, valueScale: 200, align: 'center', titles: false });
    expect(cleanAppearance({ opacity: 150.4, valueScale: 10, align: 'left', titles: 'no' })).toEqual({ opacity: 100, valueScale: 50 });
  });
  it('writes css variables for the new keys', () => {
    expect(cssVars({ accent: '#e0763a', background: 'transparent', text: '#ffffff', opacity: 80, align: 'end', valueScale: 150 })).toEqual({
      '--accent': '#e0763a',
      '--card-bg': 'transparent',
      '--text': '#ffffff',
      '--card-opacity': '0.8',
      '--card-align': 'end',
      '--value-scale': '1.5'
    });
  });
});

describe('widget look', () => {
  const file = parseAppearance({ profile: { radius: 4, accent: '#112233' }, pages: { home: { gap: 6 } }, widgets: {} });

  it('builds the widget key', () => {
    expect(widgetKey('home', 'clock')).toBe('home/clock');
  });
  it('sets a field, then clears it back to inherit', () => {
    const set = withWidgetLook(file, 'home/clock', withField({}, 'surface', 'flat'));
    expect(set.widgets['home/clock']).toEqual({ surface: 'flat' });
    expect(file.widgets).toEqual({});
    const more = withWidgetLook(set, 'home/clock', withField(set.widgets['home/clock'] ?? {}, 'opacity', 60));
    expect(more.widgets['home/clock']).toEqual({ surface: 'flat', opacity: 60 });
    const cleared = withWidgetLook(more, 'home/clock', withField(withField(more.widgets['home/clock'] ?? {}, 'surface', undefined), 'opacity', undefined));
    expect(cleared.widgets).toEqual({});
  });
  it('resolves widget over page over panel', () => {
    const set = withWidgetLook(file, 'home/clock', { radius: 20, accent: '#aabbcc' });
    expect(resolveAppearance(set, 'home', 'clock')).toEqual({ radius: 20, gap: 6, accent: '#aabbcc' });
    expect(inheritedLook(set, 'home')).toEqual({ radius: 4, gap: 6, accent: '#112233' });
  });
});

describe('contrast warning', () => {
  it('stays silent when the theme decides', () => {
    expect(lookContrast({}, {})).toBeNull();
    expect(lookContrast({ accent: '#ff0000' }, {})).toBeNull();
  });
  it('fails grey text on a grey background', () => {
    const c = lookContrast({ background: '#777777', text: '#888888' }, {});
    expect(c?.pass).toBe(false);
    expect(c?.ratio).toBeLessThan(1.5);
  });
  it('passes black on white and reports the ratio', () => {
    const c = lookContrast({ background: '#ffffff', text: '#000000' }, {});
    expect(c).toEqual({ ratio: 21, pass: true });
  });
  it('uses inherited colors and the theme for the other side', () => {
    expect(lookContrast({ background: '#ffffff' }, {})?.pass).toBe(false);
    expect(lookContrast({}, { text: '#000000' })?.pass).toBe(false);
    expect(lookContrast({ background: 'transparent' }, {})?.pass).toBe(true);
  });
});
