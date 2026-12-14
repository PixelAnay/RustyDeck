export interface WidgetCfg {
  id: string;
  type: string;
  topic?: string;
  label?: string;
  x: number;
  y: number;
  w: number;
  h: number;
  actions?: { id: string; label: string }[];
}

export function topicsOf(widgets: WidgetCfg[]): string[] {
  return widgets.map((w) => w.topic).filter((t): t is string => typeof t === 'string');
}

export function formatRate(bps: number): string {
  const units = ['B/s', 'KB/s', 'MB/s', 'GB/s'];
  let v = bps;
  let i = 0;
  while (v >= 1000 && i < units.length - 1) {
    v /= 1000;
    i++;
  }
  return `${v >= 100 || i === 0 ? Math.round(v) : v.toFixed(1)} ${units[i]}`;
}

export function sparkPath(values: number[], max?: number): string {
  if (values.length < 2) return '';
  const top = max ?? Math.max(...values, 1);
  const step = 100 / (values.length - 1);
  return values
    .map((v, i) => `${i === 0 ? 'M' : 'L'}${(i * step).toFixed(1)} ${(100 - (Math.min(v, top) / top) * 100).toFixed(1)}`)
    .join('');
}
