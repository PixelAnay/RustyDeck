import { writable, type Readable } from './store';
import type { Translate } from './context';

/** Flat message table: `{ "widget.metric.name": "Metric" }`. English is the source language. */
export type Messages = Record<string, string>;
export type MessageModule = Messages | { default: Messages };

export interface I18nOptions {
  /** English source messages. Always loaded, used as the fallback. */
  source: Messages;
  /** Lazy loaders by language tag, for example from `import.meta.glob`. A locale loads only when it is used. */
  loaders?: Record<string, () => Promise<MessageModule>>;
  locale?: string;
}

export interface I18n {
  t: Translate;
  locale: Readable<string>;
  /** Loads a language (falls back from "de-AT" to "de" to English) and makes it current. Returns the locale used. */
  setLocale(requested: string): Promise<string>;
  /** Adds English messages that load later than the core table (for example the strings of lazy widgets). Existing keys are kept. */
  extend(messages: Messages): void;
}

/** "de-AT" gives "de-AT" if a loader exists, then "de", else "en". */
export function pickLocale(requested: string, available: readonly string[]): string {
  const lower = available.map((a) => a.toLowerCase());
  const want = requested.toLowerCase();
  const exact = lower.indexOf(want);
  if (exact >= 0) return available[exact] as string;
  const base = want.split('-')[0] as string;
  const b = lower.indexOf(base);
  return b >= 0 ? (available[b] as string) : 'en';
}

export function createI18n(opts: I18nOptions): I18n {
  const loaders = opts.loaders ?? {};
  const tables = new Map<string, Messages>([['en', opts.source]]);
  const locale = writable('en');
  let current = 'en';
  let rules = new Intl.PluralRules('en');

  const lookup = (key: string): string | undefined => tables.get(current)?.[key] ?? opts.source[key];

  const t: Translate = (key, vars) => {
    let text: string | undefined;
    const n = vars?.n;
    if (typeof n === 'number') text = lookup(`${key}.${rules.select(n)}`) ?? lookup(`${key}.other`);
    text ??= lookup(key);
    if (text === undefined) return key;
    if (!vars) return text;
    return text.replace(/\{(\w+)\}/g, (whole, name: string) => (name in vars ? String(vars[name]) : whole));
  };

  async function setLocale(requested: string): Promise<string> {
    const picked = pickLocale(requested, ['en', ...Object.keys(loaders)]);
    if (!tables.has(picked)) {
      const loader = loaders[picked];
      try {
        const mod = loader ? await loader() : opts.source;
        tables.set(picked, 'default' in mod && typeof mod.default === 'object' ? (mod.default as Messages) : (mod as Messages));
      } catch (err) {
        console.warn(`rustydeck: could not load language "${picked}", using English`, err);
        return current;
      }
    }
    current = picked;
    try {
      rules = new Intl.PluralRules(picked);
    } catch {
      rules = new Intl.PluralRules('en');
    }
    locale.set(picked);
    return picked;
  }

  if (opts.locale && opts.locale !== 'en') void setLocale(opts.locale);
  function extend(messages: Messages): void {
    for (const [k, v] of Object.entries(messages)) if (!(k in opts.source)) opts.source[k] = v;
  }
  return { t, locale: { subscribe: locale.subscribe }, setLocale, extend };
}
