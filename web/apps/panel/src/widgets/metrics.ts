// Pure helpers behind the metric, meters, chart and net widgets.
import type { Formatters, Translate } from '@rustydeck/sdk';

export interface MetricRef {
  topic: string;
  field: string;
}

/** `metric: "sys.cpu.usage"` (blueprint form) or `topic: "sys.cpu"` with an optional `field` (early layouts). */
export function resolveMetric(o: Record<string, unknown>): MetricRef | null {
  if (typeof o.metric === 'string' && o.metric.includes('.')) {
    const i = o.metric.lastIndexOf('.');
    return { topic: o.metric.slice(0, i), field: o.metric.slice(i + 1) };
  }
  if (typeof o.topic === 'string' && o.topic !== '') return { topic: o.topic, field: typeof o.field === 'string' && o.field !== '' ? o.field : 'usage' };
  return null;
}

/** Name of the history array that belongs to a field: usage to history, rxBps to rxHistory, other to otherHistory. */
export function historyKey(field: string): string {
  if (field === 'usage') return 'history';
  if (field.endsWith('Bps')) return field.slice(0, -3) + 'History';
  return `${field}History`;
}

export function formatField(fmt: Formatters, field: string, v: number): string {
  if (field === 'usage' || /percent$/i.test(field)) return fmt.percent(v);
  if (/tempC$/i.test(field)) return fmt.temperature(v);
  if (/Bps$/.test(field)) return fmt.rate(v);
  if (/Bytes$/.test(field)) return fmt.bytes(v);
  return fmt.number(v);
}

/** Splits "47 °C" into the value and its unit so the unit can be drawn smaller and muted. */
export function splitUnit(formatted: string): [string, string] {
  const i = formatted.lastIndexOf('\u00a0');
  return i < 0 ? [formatted, ''] : [formatted.slice(0, i), formatted.slice(i + 1)];
}

export function numberAt(data: unknown, key: string): number | null {
  if (data === null || typeof data !== 'object') return null;
  const v = (data as Record<string, unknown>)[key];
  return typeof v === 'number' && Number.isFinite(v) ? v : null;
}

export function seriesAt(data: unknown, key: string): number[] {
  if (data === null || typeof data !== 'object') return [];
  const v = (data as Record<string, unknown>)[key];
  return Array.isArray(v) ? v.filter((x): x is number => typeof x === 'number' && Number.isFinite(x)) : [];
}

/** Scale range for a field: percent is 0 to 100, anything else needs `max` in the options. */
export function rangeOf(field: string, o: Record<string, unknown>): { min: number; max: number } | null {
  const min = typeof o.min === 'number' ? o.min : 0;
  if (typeof o.max === 'number' && o.max > min) return { min, max: o.max };
  return field === 'usage' || /percent$/i.test(field) ? { min: 0, max: 100 } : null;
}

export function fraction(value: number | null, range: { min: number; max: number } | null): number | null {
  if (value === null || !range) return null;
  return Math.min(1, Math.max(0, (value - range.min) / (range.max - range.min)));
}

export type Level = 'ok' | 'warn' | 'crit';

/** Thresholds are the user's own settings (`warnAt`, `critAt`); with none set the value never changes color. */
export function levelOf(value: number | null, o: Record<string, unknown>): Level {
  if (value === null) return 'ok';
  if (typeof o.critAt === 'number' && value >= o.critAt) return 'crit';
  if (typeof o.warnAt === 'number' && value >= o.warnAt) return 'warn';
  return 'ok';
}

const LABELS: Record<string, string> = { 'sys.cpu': 'widget.meters.cpu', 'sys.mem': 'widget.meters.mem', 'sys.net': 'widget.net.name' };

export function defaultLabel(t: Translate, topic: string): string {
  const key = LABELS[topic];
  return key ? t(key) : topic;
}

// Gauge: 240 degrees of arc, open at the bottom. Angles are in degrees, 0 = east, clockwise (SVG screen space).
export const GAUGE_START = 150;
export const GAUGE_SWEEP = 240;

export function polar(cx: number, cy: number, r: number, deg: number): { x: number; y: number } {
  const a = (deg * Math.PI) / 180;
  return { x: cx + r * Math.cos(a), y: cy + r * Math.sin(a) };
}

export interface GaugeGeometry {
  arc: string;
  ticks: Array<{ x1: number; y1: number; x2: number; y2: number; major: boolean }>;
  needle: { x1: number; y1: number; x2: number; y2: number } | null;
}

export function gaugeGeometry(frac: number | null, cx = 50, cy = 52, r = 42): GaugeGeometry {
  const a0 = polar(cx, cy, r, GAUGE_START);
  const a1 = polar(cx, cy, r, GAUGE_START + GAUGE_SWEEP);
  const f = (n: number): string => n.toFixed(2);
  const arc = `M${f(a0.x)} ${f(a0.y)}A${r} ${r} 0 1 1 ${f(a1.x)} ${f(a1.y)}`;
  const ticks = Array.from({ length: 11 }, (_, i) => {
    const deg = GAUGE_START + (GAUGE_SWEEP * i) / 10;
    const major = i % 5 === 0;
    const outer = polar(cx, cy, r, deg);
    const inner = polar(cx, cy, r - (major ? 8 : 5), deg);
    return { x1: outer.x, y1: outer.y, x2: inner.x, y2: inner.y, major };
  });
  let needle: GaugeGeometry['needle'] = null;
  if (frac !== null) {
    const deg = GAUGE_START + GAUGE_SWEEP * frac;
    const out = polar(cx, cy, r + 3, deg);
    const inn = polar(cx, cy, r - 12, deg);
    needle = { x1: inn.x, y1: inn.y, x2: out.x, y2: out.y };
  }
  return { arc, ticks, needle };
}

/** Points for a line chart inside a w x h box. The domain starts at 0 unless `min` is given. */
export function chartPoints(values: readonly number[], w: number, h: number, max?: number, min = 0): Array<[number, number]> {
  if (values.length < 2 || w <= 0 || h <= 0) return [];
  const top = max ?? Math.max(...values, min + 1);
  const span = Math.max(top - min, 1e-9);
  const step = w / (values.length - 1);
  return values.map((v, i) => [i * step, h - (Math.min(Math.max(v, min), top) - min) / span * h]);
}