import type { Formatters, Translate } from './context';

const NBSP = '\u00a0';

function known(v: number | null | undefined): v is number {
  return typeof v === 'number' && Number.isFinite(v);
}

/**
 * Locale-aware formatters. A number and its unit are separated by a no-break space (DESIGN.md section 13).
 * Unknown input (null, undefined, NaN) returns the "No data" text, never "0".
 */
export function createFormatters(locale: string, t: Translate, now: () => number = Date.now): Formatters {
  const noData = (): string => t('common.noData');
  const numbers = new Map<string, Intl.NumberFormat>();
  const nf = (digits: number): Intl.NumberFormat => {
    let f = numbers.get(String(digits));
    if (!f) {
      f = new Intl.NumberFormat(locale, { minimumFractionDigits: 0, maximumFractionDigits: digits });
      numbers.set(String(digits), f);
    }
    return f;
  };
  const number = (v: number | null | undefined, digits = 1): string => (known(v) ? nf(digits).format(v) : noData());
  const scaled = (v: number, units: string[]): string => {
    let x = Math.abs(v);
    let i = 0;
    while (x >= 1000 && i < units.length - 1) {
      x /= 1000;
      i++;
    }
    const signed = v < 0 ? -x : x;
    return `${nf(i === 0 || x >= 100 ? 0 : 1).format(signed)}${NBSP}${units[i]}`;
  };

  return {
    number,
    percent: (v) => (known(v) ? `${nf(0).format(v)}${NBSP}%` : noData()),
    bytes: (v) => (known(v) ? scaled(v, ['B', 'KB', 'MB', 'GB', 'TB']) : noData()),
    rate: (v) => (known(v) ? scaled(v, ['B/s', 'KB/s', 'MB/s', 'GB/s']) : noData()),
    temperature: (c, unit = 'C') => {
      if (!known(c)) return noData();
      const v = unit === 'F' ? (c * 9) / 5 + 32 : c;
      return `${nf(0).format(v)}${NBSP}\u00b0${unit}`;
    },
    duration: (seconds) => {
      if (!known(seconds) || seconds < 0) return noData();
      const s = Math.floor(seconds);
      const h = Math.floor(s / 3600);
      const m = Math.floor((s % 3600) / 60);
      if (h > 0) return `${h}${NBSP}h ${String(m).padStart(2, '0')}${NBSP}min`;
      if (m > 0) return `${m}${NBSP}min ${String(s % 60).padStart(2, '0')}${NBSP}s`;
      return `${s}${NBSP}s`;
    },
    time: (ms, opts) => {
      if (!known(ms)) return noData();
      return new Intl.DateTimeFormat(locale, { hour: '2-digit', minute: '2-digit', ...(opts?.seconds ? { second: '2-digit' } : {}), ...(opts?.hour12 === undefined ? {} : { hour12: opts.hour12 }) }).format(ms);
    },
    date: (ms, opts) => {
      if (!known(ms)) return noData();
      return new Intl.DateTimeFormat(locale, opts?.long ? { weekday: 'long', day: 'numeric', month: 'short' } : { day: 'numeric', month: 'short' }).format(ms);
    },
    relative: (ms) => {
      if (!known(ms)) return noData();
      const sec = Math.max(0, Math.round((now() - ms) / 1000));
      if (sec < 10) return t('time.justNow');
      if (sec < 60) return t('time.secAgo', { n: sec });
      const min = Math.floor(sec / 60);
      if (min < 60) return t('time.minAgo', { n: min });
      const h = Math.floor(min / 60);
      if (h < 24) return t('time.hourAgo', { n: h });
      return t('time.dayAgo', { n: Math.floor(h / 24) });
    }
  };
}
