import { describe, expect, it } from 'vitest';
import { createFormatters } from '@rustydeck/sdk';
import { chartPoints, defaultLabel, formatField, fraction, gaugeGeometry, historyKey, levelOf, numberAt, polar, rangeOf, resolveMetric, seriesAt, splitUnit } from './metrics';
import { createPanelI18n } from '../i18n';

const { t } = createPanelI18n();
const fmt = createFormatters('en-US', t);

describe('metric helpers', () => {
  it('resolves both option forms', () => {
    expect(resolveMetric({ metric: 'sys.cpu.usage' })).toEqual({ topic: 'sys.cpu', field: 'usage' });
    expect(resolveMetric({ metric: 'sys.gpu.nvidia.tempC' })).toEqual({ topic: 'sys.gpu.nvidia', field: 'tempC' });
    expect(resolveMetric({ topic: 'sys.mem' })).toEqual({ topic: 'sys.mem', field: 'usage' });
    expect(resolveMetric({ topic: 'sys.net', field: 'rxBps' })).toEqual({ topic: 'sys.net', field: 'rxBps' });
    expect(resolveMetric({})).toBeNull();
    expect(resolveMetric({ topic: '' })).toBeNull();
  });
  it('finds the history array', () => {
    expect(historyKey('usage')).toBe('history');
    expect(historyKey('rxBps')).toBe('rxHistory');
    expect(historyKey('tempC')).toBe('tempCHistory');
  });
  it('formats by field and splits the unit', () => {
    expect(splitUnit(formatField(fmt, 'usage', 47.2))).toEqual(['47', '%']);
    expect(splitUnit(formatField(fmt, 'tempC', 61))).toEqual(['61', '\u00b0C']);
    expect(splitUnit(formatField(fmt, 'rxBps', 3_200_000))).toEqual(['3.2', 'MB/s']);
    expect(splitUnit(formatField(fmt, 'usedBytes', 8_800_000_000))).toEqual(['8.8', 'GB']);
    expect(splitUnit(formatField(fmt, 'other', 3))).toEqual(['3', '']);
  });
  it('reads numbers and series defensively', () => {
    expect(numberAt({ a: 1 }, 'a')).toBe(1);
    expect(numberAt({ a: '1' }, 'a')).toBeNull();
    expect(numberAt({ a: Number.NaN }, 'a')).toBeNull();
    expect(numberAt(null, 'a')).toBeNull();
    expect(seriesAt({ h: [1, 'x', 3, null] }, 'h')).toEqual([1, 3]);
    expect(seriesAt({}, 'h')).toEqual([]);
  });
  it('finds the scale range and fraction', () => {
    expect(rangeOf('usage', {})).toEqual({ min: 0, max: 100 });
    expect(rangeOf('tempC', {})).toBeNull();
    expect(rangeOf('tempC', { max: 90 })).toEqual({ min: 0, max: 90 });
    expect(fraction(45, { min: 0, max: 90 })).toBe(0.5);
    expect(fraction(500, { min: 0, max: 100 })).toBe(1);
    expect(fraction(null, { min: 0, max: 100 })).toBeNull();
    expect(fraction(5, null)).toBeNull();
  });
  it('only colors a value past a threshold the user set', () => {
    expect(levelOf(95, {})).toBe('ok');
    expect(levelOf(75, { warnAt: 70, critAt: 90 })).toBe('warn');
    expect(levelOf(90, { warnAt: 70, critAt: 90 })).toBe('crit');
    expect(levelOf(null, { warnAt: 1 })).toBe('ok');
  });
  it('labels known topics and falls back to the topic id', () => {
    expect(defaultLabel(t, 'sys.cpu')).toBe('CPU');
    expect(defaultLabel(t, 'sys.gpu')).toBe('sys.gpu');
  });
});

describe('gauge geometry', () => {
  it('puts the needle straight up at half', () => {
    const g = gaugeGeometry(0.5);
    expect(g.needle!.x2).toBeCloseTo(50, 5);
    expect(g.needle!.y2).toBeLessThan(52 - 42);
    expect(g.ticks).toHaveLength(11);
    expect(g.ticks.filter((x) => x.major)).toHaveLength(3);
  });
  it('has no needle for an unknown value', () => {
    expect(gaugeGeometry(null).needle).toBeNull();
  });
  it('starts at the lower left and ends at the lower right', () => {
    const a = polar(50, 52, 42, 150);
    const b = polar(50, 52, 42, 390);
    expect(a.x).toBeLessThan(50);
    expect(b.x).toBeGreaterThan(50);
    expect(a.y).toBeCloseTo(b.y, 5);
    expect(gaugeGeometry(0).arc.startsWith('M')).toBe(true);
  });
});

describe('chartPoints', () => {
  it('maps values into the box, newest at the right', () => {
    expect(chartPoints([0, 50, 100], 100, 40, 100)).toEqual([[0, 40], [50, 20], [100, 0]]);
  });
  it('clamps and needs two points', () => {
    expect(chartPoints([5], 100, 40)).toEqual([]);
    expect(chartPoints([-10, 200], 10, 10, 100)).toEqual([[0, 10], [10, 0]]);
    expect(chartPoints([1, 2], 0, 10)).toEqual([]);
  });
});